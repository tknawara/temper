"""Create and independently validate the exact static release export."""

from __future__ import annotations

import argparse
import json
import os
import shutil
import struct
from pathlib import Path

from common import ROOT, TARGET, TOOLCHAIN, atomic_json, capture, sha256


# Supplement upstream packaging omissions, not the dependency/license inventory.
# The MPL and Apache texts are already in locked crate archives. Verus's root
# license is absent from its crates, so its exact upstream text is vendored.
VERUS_VERSION = "0.0.0-2026-09-06-0133"
VERUS_REVISION = "53ec5c4b0770df8ba5526adb823929fb85eb0c4b"
VERUS_LICENSE_URL = (
    f"https://raw.githubusercontent.com/verus-lang/verus/{VERUS_REVISION}/LICENSE"
)
MPL_NOTICE = "licenses/cssparser-0.35.0/LICENSE"
APACHE_NOTICE = "licenses/futf-0.1.5/LICENSE-APACHE"
VERUS_NOTICE = "licenses/supplemental/verus-LICENSE"
ISABELLE_NOTICE = "licenses/supplemental/isabelle-COPYRIGHT"
LOCAL_NOTICES = {
    VERUS_NOTICE: VERUS_LICENSE_URL,
    ISABELLE_NOTICE: (
        "https://repo.isabelle.cit.tum.de/repos/isabelle/"
        "raw-file/ee07b7738a24/COPYRIGHT"
    ),
}
NOTICE_SUPPLEMENTS = {
    ("selectors", "0.31.0"): {
        "distribution_license": "MPL-2.0",
        "notices": [MPL_NOTICE],
        "attribution": [],
        "attribution_sources": [],
    },
    ("fxhash", "0.2.1"): {
        # Select the Apache alternative offered by Cargo.toml and lib.rs.
        "distribution_license": "Apache-2.0",
        "notices": [APACHE_NOTICE],
        "attribution": ["Copyright 2015 The Rust Project Developers."],
        "attribution_sources": ["https://docs.rs/crate/fxhash/0.2.1/source/lib.rs"],
    },
    ("mac", "0.1.1"): {
        # Upstream supplies an author and MIT/Apache-2.0, not a copyright year.
        "distribution_license": "Apache-2.0",
        "notices": [APACHE_NOTICE],
        "attribution": [],
        "attribution_sources": [],
    },
    ("verus_builtin", VERUS_VERSION): {
        "distribution_license": "MIT",
        "notices": [VERUS_NOTICE],
        "attribution": ["Copyright (c) 2021 The Verus Contributors"],
        "attribution_sources": [VERUS_LICENSE_URL],
    },
    ("vstd", VERUS_VERSION): {
        # Preserve embedded proof-source notices conservatively, even when
        # ghost-code erasure removes those implementations from the executable.
        "distribution_license": "MIT AND BSD-3-Clause",
        "notices": [VERUS_NOTICE, ISABELLE_NOTICE],
        "attribution": [
            "Copyright (c) 2021 The Verus Contributors",
            "Original: Copyright (c) Microsoft Corporation",
            "Modifications and Extensions: Copyright by the contributors to the Dafny Project",
            "Copyright (c) 1986-2024, University of Cambridge, "
            "Technische Universitaet Muenchen, and contributors.",
            "Isabelle/HOL authors: Tobias Nipkow, Lawrence C Paulson, Markus Wenzel, "
            "Jeremy Avigad, Andrei Popescu",
        ],
        "attribution_sources": [
            VERUS_LICENSE_URL,
            f"https://docs.rs/crate/vstd/{VERUS_VERSION}/source/arithmetic/power.rs",
            f"https://docs.rs/crate/vstd/{VERUS_VERSION}/source/iset.rs",
        ],
    },
}


def crate_source_url(name: str, version: str) -> str:
    return f"https://static.crates.io/crates/{name}/{name}-{version}.crate"


def elf(path: Path) -> dict[str, object]:
    data = path.read_bytes()
    if len(data) < 64 or data[:7] != b"\x7fELF\x02\x01\x01":
        raise ValueError("artifact is not a little-endian ELF64 executable")
    header = struct.unpack_from("<HHIQQQIHHHHHH", data, 16)
    kind, machine, _, _, offset, _, _, _, entry_size, count, _, _, _ = header
    if machine != 62 or kind not in (2, 3) or entry_size != 56:
        raise ValueError("artifact is not an x86_64 executable")
    if count == 0 or offset + entry_size * count > len(data):
        raise ValueError("invalid ELF program-header table")
    for index in range(count):
        p_type, _, file_offset, _, _, size, _, _ = struct.unpack_from(
            "<IIQQQQQQ", data, offset + index * entry_size
        )
        if file_offset + size > len(data):
            raise ValueError("ELF segment outside file")
        if p_type == 3:
            raise ValueError("ELF contains PT_INTERP; not static")
        if p_type == 2:
            if size % 16:
                raise ValueError("malformed ELF dynamic segment")
            for position in range(file_offset, file_offset + size, 16):
                tag, _ = struct.unpack_from("<qQ", data, position)
                if tag == 1:
                    raise ValueError("ELF contains DT_NEEDED; not static")
    return {
        "format": "ELF64",
        "machine": "x86_64",
        "pt_interp": False,
        "dt_needed": False,
    }


def dependency_licenses(
    output: Path, packages: list[dict[str, object]]
) -> list[dict[str, object]]:
    """Export locked crate notices and exact, freely downloadable source URLs."""
    notices = []
    for package in sorted(packages, key=lambda item: (item["name"], item["version"])):
        if package["source"] is None:
            continue
        if package["source"] != "registry+https://github.com/rust-lang/crates.io-index":
            raise ValueError(f"source availability needs review: {package['source']}")
        source_url = crate_source_url(package["name"], package["version"])
        browser_url = (
            f"https://docs.rs/crate/{package['name']}/{package['version']}/source/"
        )
        directory = Path(package["manifest_path"]).parent
        targets = []
        for pattern in ("LICENSE*", "LICENCE*", "COPYING*", "NOTICE*"):
            targets.extend(path for path in directory.glob(pattern) if path.is_file())
        if package.get("license_file"):
            targets.append(directory / package["license_file"])
        recorded = []
        provenance = {}
        for source in sorted(set(targets)):
            destination = (
                output
                / "licenses"
                / f"{package['name']}-{package['version']}"
                / source.name
            )
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, destination)
            recorded.append(str(destination.relative_to(output)))
            provenance[recorded[-1]] = (
                browser_url + source.relative_to(directory).as_posix()
            )
        notices.append(
            {
                "name": package["name"],
                "version": package["version"],
                "license": package["license"],
                "authors": package.get("authors", []),
                "repository": package.get("repository"),
                "source_url": source_url,
                "source_availability": (
                    "The exact source code is freely available in this crate archive, "
                    "under the package's stated license. MPL-covered source remains "
                    "available under MPL-2.0."
                ),
                "attribution": list(package.get("authors", [])),
                "attribution_sources": [browser_url + "Cargo.toml"],
                "notices": recorded,
                "notice_sources": provenance,
            }
        )
    by_notice = {
        path: origin
        for package in notices
        for path, origin in package["notice_sources"].items()
    }
    for package in notices:
        supplement = NOTICE_SUPPLEMENTS.get((package["name"], package["version"]))
        if supplement is None:
            continue
        package["distribution_license"] = supplement["distribution_license"]
        package["attribution"].extend(supplement["attribution"])
        package["attribution_sources"].extend(supplement["attribution_sources"])
        for relative in supplement["notices"]:
            if relative in LOCAL_NOTICES and relative not in by_notice:
                destination = output / relative
                destination.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(ROOT / "dev/notices" / destination.name, destination)
                by_notice[relative] = LOCAL_NOTICES[relative]
            if relative not in by_notice or not (output / relative).is_file():
                raise ValueError(f"missing supplemental dependency notice: {relative}")
            if relative not in package["notices"]:
                package["notices"].append(relative)
            package["notice_sources"][relative] = by_notice[relative]
    atomic_json(output / "licenses/dependencies.json", notices)
    return notices


def licenses(output: Path) -> list[dict[str, object]]:
    metadata = json.loads(
        capture(["cargo", "metadata", "--offline", "--locked", "--format-version", "1"])
    )
    notices = dependency_licenses(output, metadata["packages"])
    rust_docs = Path(capture(["rustc", "--print", "sysroot"])) / "share/doc/rust"
    runtime = output / "licenses/runtime"
    runtime.mkdir(parents=True, exist_ok=True)
    for name in ("COPYRIGHT.html", "COPYRIGHT-library.html"):
        shutil.copyfile(rust_docs / name, runtime / name)
    shutil.copytree(rust_docs / "licenses", runtime / "licenses", dirs_exist_ok=True)
    shutil.copyfile("/usr/share/doc/musl/copyright", runtime / "musl-COPYRIGHT")
    return notices


def manifest(output: Path, source: str, lock: str, target: str) -> None:
    static = elf(output / "temper")
    licenses(output)
    inventory = {
        str(path.relative_to(output)): sha256(path)
        for path in sorted(output.rglob("*"))
        if path.is_file()
    }
    atomic_json(
        output / "manifest.json",
        {
            "schema_version": 1,
            "source_sha256": source,
            "lock_sha256": lock,
            "target": target,
            "toolchain": TOOLCHAIN,
            "dockerfile_sha256": sha256(ROOT / "Dockerfile"),
            "artifact_sha256": sha256(output / "temper"),
            "files": inventory,
            "elf": static,
            "version": capture([str(output / "temper"), "--version"]),
        },
    )


def validate(
    output: Path, source: str | None = None, lock: str | None = None
) -> dict[str, object]:
    manifest_path = output / "manifest.json"
    if manifest_path.is_symlink() or not manifest_path.is_file():
        raise ValueError("release manifest must be a regular file")
    record = json.loads(manifest_path.read_text())
    if (
        record.get("schema_version") != 1
        or record.get("target") != TARGET
        or record.get("toolchain") != TOOLCHAIN
    ):
        raise ValueError("release manifest schema/target/toolchain mismatch")
    if source is not None and record.get("source_sha256") != source:
        raise ValueError("export belongs to another source candidate")
    if lock is not None and record.get("lock_sha256") != lock:
        raise ValueError("export belongs to another lockfile")
    inventory = record.get("files", {})
    if not {"temper", "LICENSE", "licenses/dependencies.json"}.issubset(inventory):
        raise ValueError("export lacks required executable/licence inventory")
    actual = set()
    for path in output.rglob("*"):
        if path.is_symlink():
            raise ValueError("release export contains a symlink")
        if path.is_file() and path != manifest_path:
            relative = path.relative_to(output).as_posix()
            actual.add(relative)
            if inventory.get(relative) != sha256(path):
                raise ValueError(f"release inventory mismatch: {relative}")
    if actual != set(inventory) or record.get("artifact_sha256") != sha256(
        output / "temper"
    ):
        raise ValueError("release contains missing, extra or mismatched files")
    dependencies = json.loads((output / "licenses/dependencies.json").read_text())
    for package in dependencies:
        if package.get("source_url") != crate_source_url(
            package["name"], package["version"]
        ):
            raise ValueError("dependency lacks exact-version source availability")
        supplement = NOTICE_SUPPLEMENTS.get((package["name"], package["version"]))
        if supplement and not set(supplement["notices"]).issubset(package["notices"]):
            raise ValueError("dependency lacks supplemental distribution notices")
        for notice in package["notices"]:
            if notice not in inventory or not package.get("notice_sources", {}).get(
                notice
            ):
                raise ValueError(f"dependency notice is not inventoried: {notice}")
    if not os.access(output / "temper", os.X_OK):
        raise ValueError("release binary is not executable")
    elf(output / "temper")
    return record


def install(output: Path, prefix: Path) -> None:
    record = validate(output)
    binary_dir = prefix / "bin"
    binary_dir.mkdir(parents=True, exist_ok=True)
    temporary = binary_dir / f".temper.{os.getpid()}.tmp"
    try:
        shutil.copyfile(output / "temper", temporary)
        temporary.chmod(0o755)
        if sha256(temporary) != record["artifact_sha256"]:
            raise ValueError("installed bytes differ from qualified export")
        with temporary.open("rb") as stream:
            os.fsync(stream.fileno())
        temporary.replace(binary_dir / "temper")
    finally:
        temporary.unlink(missing_ok=True)
    notices = prefix / "share/temper"
    notices.mkdir(parents=True, exist_ok=True)
    for name in ("LICENSE", "manifest.json"):
        shutil.copyfile(output / name, notices / name)
    shutil.copytree(output / "licenses", notices / "licenses", dirs_exist_ok=True)
    print(
        json.dumps(
            {
                "installed": str(binary_dir / "temper"),
                "artifact_sha256": record["artifact_sha256"],
            }
        )
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("operation", choices=("manifest", "check", "install"))
    parser.add_argument("directory", type=Path)
    parser.add_argument("arguments", nargs="*")
    args = parser.parse_args()
    if args.operation == "manifest":
        manifest(args.directory, *args.arguments)
    elif args.operation == "check":
        print(json.dumps(validate(args.directory, *args.arguments), sort_keys=True))
    elif len(args.arguments) == 1:
        install(args.directory, Path(args.arguments[0]))
    else:
        parser.error("install needs exactly one prefix")


if __name__ == "__main__":
    main()
