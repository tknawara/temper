"""Real file-boundary regression tests for qualification, not simulated gates."""

from __future__ import annotations

import copy
import datetime
import json
import os
import struct
import subprocess
import tempfile
import unittest
from pathlib import Path

from artifact import dependency_licenses, elf, install, validate
from common import atomic_json, sha256, source_digest
from gates import reusable
from cache_inputs import CACHE_SIGNATURE, initialize_target, prepare


class ReceiptTests(unittest.TestCase):
    def test_receipt_requires_every_exact_input_and_untampered_evidence(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            evidence = root / "output.log"
            evidence.write_text("observed output\n")
            identity = {
                "source_sha256": "source",
                "artifact_sha256": "artifact",
                "tools": {"compiler": "pinned"},
                "gate": "test",
                "lock_sha256": "lock",
            }
            receipt = root / "receipt.json"
            expires = (
                datetime.datetime.now(datetime.timezone.utc)
                + datetime.timedelta(hours=1)
            ).isoformat()
            record = {
                "schema_version": 1,
                "status": "passed",
                "inputs": identity,
                "expires_at": expires,
                "evidence": {str(evidence): sha256(evidence)},
            }
            atomic_json(receipt, record)
            self.assertTrue(reusable(receipt, identity))
            for field in identity:
                different = copy.deepcopy(identity)
                different[field] = "changed"
                self.assertFalse(reusable(receipt, different), field)
            evidence.write_text("tampered\n")
            self.assertFalse(reusable(receipt, identity))
            evidence.unlink()
            self.assertFalse(reusable(receipt, identity))

    def test_failed_interrupted_expired_and_partial_receipts_never_reuse(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            evidence = root / "evidence"
            evidence.write_bytes(b"evidence")
            path = root / "receipt.json"
            identity = {"source": "one"}
            record = {
                "schema_version": 1,
                "inputs": identity,
                "status": "passed",
                "expires_at": "2999-01-01T00:00:00+00:00",
                "evidence": {str(evidence): sha256(evidence)},
            }
            for change in (
                {"schema_version": 2},
                {"schema_version": True},
                {"schema_version": None},
                {"status": "failed"},
                {"status": "interrupted"},
                {"expires_at": "2000-01-01T00:00:00+00:00"},
                {"evidence": {}},
                {"evidence": []},
            ):
                atomic_json(path, record | change)
                self.assertFalse(reusable(path, identity))
            path.write_text('{"status":')
            self.assertFalse(reusable(path, identity))
            for malformed in ("[]", "null", "true"):
                path.write_text(malformed)
                self.assertFalse(reusable(path, identity))

    def test_source_identity_binds_paths_bytes_and_executable_mode(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "input"
            source.write_bytes(b"first")
            before = source_digest(root)
            source.write_bytes(b"second")
            self.assertNotEqual(before, source_digest(root))
            source.write_bytes(b"first")
            self.assertEqual(before, source_digest(root))
            source.chmod(0o755)
            self.assertNotEqual(before, source_digest(root))
            source.chmod(0o644)
            source.rename(root / "renamed")
            self.assertNotEqual(before, source_digest(root))
            (root / "link").symlink_to("renamed")
            with self.assertRaises(ValueError):
                source_digest(root)


class CompilationCacheTests(unittest.TestCase):
    def test_empty_target_initializes_cargo_tag_without_adopting_files(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            for name, exists in (("absent", False), ("empty", True)):
                with self.subTest(name=name):
                    target = Path(directory) / name
                    if exists:
                        target.mkdir()
                    self.assertTrue(initialize_target(target))
                    self.assertTrue(
                        (target / "CACHEDIR.TAG")
                        .read_bytes()
                        .startswith(CACHE_SIGNATURE)
                    )
                    self.assertFalse(initialize_target(target))

    def test_known_tagged_cache_preserves_dependency_bytes(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            target = Path(directory)
            tag = target / "CACHEDIR.TAG"
            original = CACHE_SIGNATURE + b"\n# Created by Cargo\n"
            tag.write_bytes(original)
            dependency = target / "debug/deps/dependency.rlib"
            dependency.parent.mkdir(parents=True)
            dependency.write_bytes(b"existing dependency cache")
            self.assertFalse(initialize_target(target))
            self.assertEqual(tag.read_bytes(), original)
            self.assertEqual(dependency.read_bytes(), b"existing dependency cache")

    def test_unknown_nonempty_and_malformed_tag_are_never_adopted(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for name, filename, content in (
                ("foreign", "important.txt", b"not disposable"),
                ("marker-only", ".temper-inputs-host-checks.json", b"{}"),
                ("malformed", "CACHEDIR.TAG", b"not a Cargo cache tag"),
                ("empty-tag", "CACHEDIR.TAG", b""),
            ):
                with self.subTest(name=name):
                    target = root / name
                    target.mkdir()
                    entry = target / filename
                    entry.write_bytes(content)
                    with self.assertRaises(ValueError):
                        initialize_target(target)
                    self.assertEqual(list(target.iterdir()), [entry])
                    self.assertEqual(entry.read_bytes(), content)

    def test_symlink_target_and_tag_are_not_adopted(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            real = root / "real"
            real.mkdir()
            link = root / "target"
            link.symlink_to(real, target_is_directory=True)
            with self.assertRaises(ValueError):
                initialize_target(link)
            outside = root / "tag"
            outside.write_bytes(CACHE_SIGNATURE)
            (real / "CACHEDIR.TAG").symlink_to(outside)
            with self.assertRaises(ValueError):
                initialize_target(real)
            self.assertEqual(outside.read_bytes(), CACHE_SIGNATURE)

    def test_changed_bytes_with_older_mtime_cannot_reuse_workspace_code(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "src").mkdir()
            dependency = root / "vendor/cache-dependency"
            (dependency / "src").mkdir(parents=True)
            (dependency / "Cargo.toml").write_text(
                '[package]\nname="cache-dependency"\nversion="0.0.0"\nedition="2024"\n'
            )
            (dependency / "src/lib.rs").write_text(
                "pub fn value(input: &str) -> &str { input }\n"
            )
            (root / "Cargo.toml").write_text(
                '[package]\nname="cache-canary"\nversion="0.0.0"\nedition="2024"\n'
                '[workspace]\nexclude=["vendor/cache-dependency"]\n'
                '[dependencies]\ncache-dependency={path="vendor/cache-dependency"}\n'
            )
            source = root / "src/main.rs"
            source.write_text(
                'fn main() { println!("{}", cache_dependency::value("first")); }\n'
            )
            manifest = str(root / "Cargo.toml")
            subprocess.run(
                [
                    "cargo",
                    "generate-lockfile",
                    "--offline",
                    "--manifest-path",
                    manifest,
                ],
                check=True,
                capture_output=True,
                timeout=30,
            )
            target = root / "target"
            # A BuildKit cache mount already exists even on the cold path.
            target.mkdir()
            command = [
                "cargo",
                "build",
                "--offline",
                "--locked",
                "--manifest-path",
                manifest,
                "--target-dir",
                str(target),
            ]
            cold = prepare(root, target)
            self.assertTrue(cold["cache_initialized"])
            self.assertFalse(cold["workspace_invalidated"])
            subprocess.run(command, check=True, capture_output=True, timeout=60)
            self.assertEqual(
                subprocess.check_output(
                    [str(target / "debug/cache-canary")], text=True
                ).strip(),
                "first",
            )
            dependencies = {
                path: (sha256(path), path.stat().st_mtime_ns)
                for path in (target / "debug/deps").glob("libcache_dependency-*.rlib")
            }
            self.assertTrue(dependencies, "the real dependency must have compiled")
            source.write_text(
                'fn main() { println!("{}", cache_dependency::value("second")); }\n'
            )
            os.utime(source, ns=(1, 1))
            self.assertTrue(prepare(root, target)["workspace_invalidated"])
            subprocess.run(command, check=True, capture_output=True, timeout=60)
            self.assertEqual(
                subprocess.check_output(
                    [str(target / "debug/cache-canary")], text=True
                ).strip(),
                "second",
            )
            self.assertFalse(prepare(root, target)["workspace_invalidated"])
            self.assertEqual(
                dependencies,
                {
                    path: (sha256(path), path.stat().st_mtime_ns)
                    for path in dependencies
                },
                "workspace invalidation must preserve compiled dependencies",
            )


class DependencyNoticeTests(unittest.TestCase):
    @staticmethod
    def package(root: Path, name: str, version: str, license: str) -> dict[str, object]:
        directory = root / f"{name}-{version}"
        directory.mkdir()
        return {
            "name": name,
            "version": version,
            "license": license,
            "source": "registry+https://github.com/rust-lang/crates.io-index",
            "manifest_path": str(directory / "Cargo.toml"),
            "authors": [f"{name} fixture author"],
            "repository": f"https://example.org/{name}",
        }

    def test_missing_upstream_notices_and_exact_sources_survive_installation(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            output = root / "export"
            output.mkdir()
            version = "0.0.0-2026-09-06-0133"
            packages = [
                self.package(root, "cssparser", "0.35.0", "MPL-2.0"),
                self.package(root, "dtoa-short", "0.3.5", "MPL-2.0"),
                self.package(root, "futf", "0.1.5", "MIT/Apache-2.0"),
                self.package(root, "selectors", "0.31.0", "MPL-2.0"),
                self.package(root, "fxhash", "0.2.1", "Apache-2.0/MIT"),
                self.package(root, "mac", "0.1.1", "MIT/Apache-2.0"),
                self.package(root, "vstd", version, "MIT"),
                self.package(root, "verus_builtin", version, "MIT"),
            ]
            for package, filename in (
                (packages[0], "LICENSE"),
                (packages[1], "LICENSE"),
                (packages[2], "LICENSE-APACHE"),
            ):
                (Path(package["manifest_path"]).parent / filename).write_text(
                    f"fixture {package['license']} text\n"
                )
            records = dependency_licenses(output, packages)
            by_name = {package["name"]: package for package in records}
            for package in records:
                name, version = package["name"], package["version"]
                self.assertEqual(
                    package["source_url"],
                    f"https://static.crates.io/crates/{name}/{name}-{version}.crate",
                )
                self.assertIn(f"{name} fixture author", package["attribution"])
                self.assertTrue(package["notices"], name)
                for notice in package["notices"]:
                    self.assertTrue((output / notice).is_file(), notice)
                    self.assertTrue(package["notice_sources"][notice])
            self.assertEqual(
                by_name["selectors"]["notices"], ["licenses/cssparser-0.35.0/LICENSE"]
            )
            self.assertEqual(by_name["mac"]["distribution_license"], "Apache-2.0")
            self.assertIn(
                "Copyright 2015 The Rust Project Developers.",
                by_name["fxhash"]["attribution"],
            )
            verus_notice = output / "licenses/supplemental/verus-LICENSE"
            self.assertIn(
                "Copyright (c) 2021 The Verus Contributors", verus_notice.read_text()
            )
            self.assertIn(
                "licenses/supplemental/isabelle-COPYRIGHT", by_name["vstd"]["notices"]
            )
            (output / "temper").write_bytes(ElfTests.image(1))
            (output / "temper").chmod(0o755)
            (output / "LICENSE").write_text("fixture project license\n")
            inventory = {
                path.relative_to(output).as_posix(): sha256(path)
                for path in output.rglob("*")
                if path.is_file()
            }
            record = {
                "schema_version": 1,
                "target": "x86_64-unknown-linux-musl",
                "toolchain": "1.98.0",
                "artifact_sha256": sha256(output / "temper"),
                "files": inventory,
            }
            atomic_json(output / "manifest.json", record)
            prefix = root / "installed"
            install(output, prefix)
            for relative, digest in inventory.items():
                installed = (
                    prefix / "bin/temper"
                    if relative == "temper"
                    else prefix / "share/temper" / relative
                )
                self.assertEqual(sha256(installed), digest, relative)
            # Even a rehashed manifest must not hide an omitted shared notice.
            omitted = "licenses/supplemental/verus-LICENSE"
            (output / omitted).unlink()
            del record["files"][omitted]
            atomic_json(output / "manifest.json", record)
            with self.assertRaises(ValueError):
                validate(output)

    def test_missing_shared_text_cannot_silently_export_empty_notices(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            package = self.package(root, "selectors", "0.31.0", "MPL-2.0")
            with self.assertRaises(ValueError):
                dependency_licenses(root / "export", [package])

    def test_unknown_registry_cannot_receive_a_false_crates_io_source_url(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            package = self.package(root, "example", "1.0.0", "MIT")
            package["source"] = "registry+https://example.org/index"
            with self.assertRaises(ValueError):
                dependency_licenses(root / "export", [package])


class ElfTests(unittest.TestCase):
    @staticmethod
    def image(program_type: int, dynamic_tag: int = 0) -> bytes:
        identification = b"\x7fELF\x02\x01\x01" + bytes(9)
        header = struct.pack(
            "<HHIQQQIHHHHHH", 2, 62, 1, 0, 64, 0, 0, 64, 56, 1, 0, 0, 0
        )
        program = struct.pack("<IIQQQQQQ", program_type, 0, 120, 0, 0, 16, 16, 8)
        return identification + header + program + struct.pack("<qQ", dynamic_tag, 0)

    def test_interpreter_and_needed_are_independently_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            binary = Path(directory) / "temper"
            binary.write_bytes(self.image(1))
            self.assertEqual(elf(binary)["machine"], "x86_64")
            for program, tag in ((3, 0), (2, 1)):
                binary.write_bytes(self.image(program, tag))
                with self.assertRaises(ValueError):
                    elf(binary)
            binary.write_bytes(b"not ELF")
            with self.assertRaises(ValueError):
                elf(binary)

    def test_manifest_rejects_tampered_or_missing_binary(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "temper").write_bytes(self.image(1))
            (root / "temper").chmod(0o755)
            (root / "LICENSE").write_text("fixture licence")
            (root / "licenses").mkdir()
            (root / "licenses/dependencies.json").write_text("[]\n")
            inventory = {
                str(path.relative_to(root)): sha256(path)
                for path in root.rglob("*")
                if path.is_file()
            }
            record = {
                "schema_version": 1,
                "source_sha256": "source",
                "lock_sha256": "lock",
                "target": "x86_64-unknown-linux-musl",
                "toolchain": "1.98.0",
                "artifact_sha256": sha256(root / "temper"),
                "files": inventory,
            }
            (root / "manifest.json").write_text(json.dumps(record))
            validate(root, "source", "lock")
            with self.assertRaises(ValueError):
                validate(root, "different", "lock")
            (root / "temper").write_bytes(self.image(1) + b"tamper")
            with self.assertRaises(ValueError):
                validate(root)
            (root / "temper").unlink()
            with self.assertRaises(ValueError):
                validate(root)


if __name__ == "__main__":
    unittest.main()
