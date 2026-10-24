#!/usr/bin/env python3
"""Concrete rejection tests for the pack/result boundary and lesson publication."""

import base64
import copy
import hashlib
from html.parser import HTMLParser
import os
from pathlib import Path
import subprocess
import sys
import shutil
import tempfile
import unittest
from urllib.error import HTTPError
from urllib.parse import urljoin
from urllib.request import Request, urlopen

import catalog_tool as c

ROOT = Path(__file__).resolve().parents[1]
PACK_PATHS = {
    c.read_json(ROOT / "catalog" / entry["path"] / "pack.json")["id"]: ROOT
    / "catalog"
    / entry["path"]
    for entry in c.read_json(ROOT / "catalog/catalog.json")["packs"]
}
PACK = PACK_PATHS["git-loose-objects"]
RUST_ARTIFACTS = {
    "binary-cli": "bytepipe",
    "git-loose-objects": "tinygit",
    "redis-server": "tinyredis",
}


class ContractTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls._temporary = tempfile.TemporaryDirectory(prefix="temper-contract-")
        cls.addClassCleanup(cls._temporary.cleanup)
        cls._manifest = c.load_pack(PACK)
        cls._captures = {}
        for mutant in cls._manifest["mutants"]:
            if mutant["profile"] != "python":
                continue
            index = next(
                i
                for i, stage in enumerate(cls._manifest["stages"])
                if stage["id"] == mutant["stage"]
            )
            output = Path(cls._temporary.name) / mutant["id"]
            result = c.run_candidate(
                PACK,
                cls._manifest,
                "python",
                PACK / mutant["path"],
                cls._manifest["stages"][: index + 1],
                output,
            )
            killed = {
                test["id"] for test in result["tests"] if test["status"] == "fail"
            }
            if result["status"] != "fail" or not set(mutant["kill_tests"]).issubset(
                killed
            ):
                raise AssertionError(
                    f"mutant did not produce its required learner failures: {mutant['id']}"
                )
            cls._captures[mutant["id"]] = (c.read_json(output / "request.json"), result)

    def setUp(self):
        self.manifest = self._manifest
        self.request, self.result = copy.deepcopy(self._captures["append-newline"])
        self.diagnostic = copy.deepcopy(
            next(t for t in self.result["tests"] if t["status"] == "fail")[
                "diagnostics"
            ][0]
        )

    def test_native_author_request_executes_catalog_adapters(self):
        with tempfile.TemporaryDirectory(prefix="temper-native-contract-") as directory:
            parent = Path(directory) / os.fsdecode(b"opaque-\xff-{run}")
            parent.mkdir()
            for pack_id in RUST_ARTIFACTS:
                pack = parent / pack_id
                shutil.copytree(PACK_PATHS[pack_id], pack)
                manifest = c.load_pack(pack)
                stage = manifest["stages"][0]
                for profile in ("python", "rust"):
                    with self.subTest(pack=pack_id, profile=profile):
                        output = parent / (pack_id + "-" + profile + "-run")
                        result = c.run_candidate(
                            pack,
                            manifest,
                            profile,
                            pack / stage["solutions"][profile],
                            [stage],
                            output,
                        )
                        self.assertEqual(
                            result["status"],
                            "pass",
                            {
                                "result": result,
                                "build_log": (output / "build.log").read_text(
                                    errors="replace"
                                )[:16384],
                            },
                        )
                        request = c.read_json(output / "request.json")
                        self.assertEqual(
                            bytes(request["run_dir"]["unix_bytes"]), os.fsencode(output)
                        )
                        self.assertTrue(
                            any(
                                isinstance(argument, dict)
                                for argument in request["candidate_argv"]
                            )
                        )
                        if profile == "rust":
                            provenance = c.read_json(
                                output / "artifact/build-inputs.json"
                            )
                            self.assertEqual(
                                bytes(provenance["source_root"]["unix_bytes"]),
                                os.fsencode(output / "workspace"),
                            )
                            self.assertFalse(
                                Path(provenance["compiled_source_root"]).exists()
                            )

    def test_native_compiler_configuration_is_explicitly_rejected(self):
        with tempfile.TemporaryDirectory(prefix="temper-native-config-") as directory:
            for pack_id, executable in RUST_ARTIFACTS.items():
                with self.subTest(pack=pack_id):
                    pack = PACK_PATHS[pack_id]
                    environment = dict(
                        os.environ, CARGO_HOME=os.fsdecode(b"/tmp/unsupported-\xff")
                    )
                    completed = subprocess.run(
                        [
                            sys.executable,
                            str(pack / "tools/build.py"),
                            "rust",
                            str(pack / "solutions/rust/s01"),
                            str(Path(directory) / pack_id),
                        ],
                        env=environment,
                        capture_output=True,
                        text=True,
                    )
                    self.assertNotEqual(completed.returncode, 0)
                    self.assertFalse((Path(directory) / pack_id / executable).exists())

    def test_compiler_configuration_remains_effective(self):
        registry = (
            Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry"
        )
        with tempfile.TemporaryDirectory(prefix="temper-compiler-flags-") as directory:
            root = Path(directory)
            for pack_id, executable in RUST_ARTIFACTS.items():
                pack = PACK_PATHS[pack_id]
                source = root / pack_id
                shutil.copytree(pack / "solutions/rust/s01", source)
                (source / "src/main.rs").write_text(
                    '#[cfg(temper_config)] fn main() { println!("configured"); }\n'
                    '#[cfg(not(temper_config))] fn main() { println!("missing"); }\n'
                )
                for setting in ("environment", "home-config"):
                    with self.subTest(pack=pack_id, setting=setting):
                        home = root / f"{pack_id}-{setting}-cargo"
                        home.mkdir()
                        (home / "registry").symlink_to(
                            registry, target_is_directory=True
                        )
                        environment = {
                            key: value
                            for key, value in os.environ.items()
                            if key != "RUSTFLAGS"
                            and not (
                                key.startswith("CARGO_") and key.endswith("RUSTFLAGS")
                            )
                        }
                        environment["CARGO_HOME"] = str(home)
                        if setting == "environment":
                            environment["CARGO_BUILD_RUSTFLAGS"] = "--cfg temper_config"
                        else:
                            (home / "config.toml").write_text(
                                '[build]\nrustflags = ["--cfg", "temper_config"]\n'
                            )
                        output = root / f"{pack_id}-{setting}-output"
                        completed = subprocess.run(
                            [
                                sys.executable,
                                str(pack / "tools/build.py"),
                                "rust",
                                str(source),
                                str(output),
                            ],
                            env=environment,
                            capture_output=True,
                            timeout=120,
                        )
                        self.assertEqual(completed.returncode, 0, completed.stderr)
                        observed = subprocess.check_output(
                            [str(output / executable)], timeout=10
                        )
                        self.assertEqual(observed, b"configured\n")

    def test_missing_diagnostic_is_harness_error(self):
        next(t for t in self.result["tests"] if t["status"] == "fail")[
            "diagnostics"
        ] = []
        with self.assertRaises(ValueError):
            c.validate_result(self.result, self.request, self.manifest)

    def test_duplicate_test_cannot_replace_missing_test(self):
        self.result["tests"][1] = copy.deepcopy(self.result["tests"][0])
        with self.assertRaises(ValueError):
            c.validate_result(self.result, self.request, self.manifest)

    def test_empty_success_rejected(self):
        self.result["tests"] = []
        self.result["status"] = "pass"
        with self.assertRaises(ValueError):
            c.validate_result(self.result, self.request, self.manifest)

    def test_stale_candidate_result_rejected(self):
        self.result["candidate_digest"] = "sha256:" + "0" * 64
        with self.assertRaises(ValueError):
            c.validate_result(self.result, self.request, self.manifest)

    def test_evidence_tampering_rejected(self):
        self.diagnostic["sources"][0]["content"] = base64.b64encode(b"changed").decode()
        with self.assertRaises(ValueError):
            c.validate_diagnostic(self.diagnostic, "s04")

    def test_out_of_bounds_label_rejected(self):
        self.diagnostic["labels"][0]["end"] = 100000
        with self.assertRaises(ValueError):
            c.validate_diagnostic(self.diagnostic, "s04")

    def test_unknown_source_rejected(self):
        self.diagnostic["labels"][0]["source_id"] = "invented"
        with self.assertRaises(ValueError):
            c.validate_diagnostic(self.diagnostic, "s04")

    def test_utf8_boundaries_and_eof(self):
        raw = "é".encode()
        self.diagnostic["sources"] = [
            dict(
                id="text",
                name="output",
                encoding="utf8",
                content="é",
                sha256=hashlib.sha256(raw).hexdigest(),
            )
        ]
        self.diagnostic["labels"] = [
            dict(
                source_id="text", start=1, end=2, role="primary", message="bad boundary"
            )
        ]
        with self.assertRaises(ValueError):
            c.validate_diagnostic(self.diagnostic, "s04")
        self.diagnostic["labels"][0].update(
            start=2, end=2, message="Missing byte at EOF"
        )
        c.validate_diagnostic(self.diagnostic, "s04")

    def test_missing_help_rejected(self):
        self.diagnostic["help"] = []
        with self.assertRaises(ValueError):
            c.validate_diagnostic(self.diagnostic, "s04")

    def test_wrong_lesson_stage_rejected(self):
        self.diagnostic["lesson"]["stage_id"] = "s01"
        with self.assertRaises(ValueError):
            c.validate_diagnostic(self.diagnostic, "s04")

    def test_native_exit_and_timeout(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)
            self.assertEqual(
                c.execute(
                    [sys.executable, "-c", "raise SystemExit(7)"],
                    path,
                    path / "exit.log",
                    1,
                ),
                7,
            )
            with self.assertRaises(subprocess.TimeoutExpired):
                c.execute(
                    [sys.executable, "-c", "import time; time.sleep(10)"],
                    path,
                    path / "timeout.log",
                    0.05,
                )

    def test_all_diagnostic_anchors_exist(self):
        class Anchors(HTMLParser):
            def __init__(self):
                super().__init__()
                self.ids = set()

            def handle_starttag(self, tag, attrs):
                self.ids.update(value for name, value in attrs if name == "id")

        published = {}
        for stage in self.manifest["stages"]:
            parser = Anchors()
            parser.feed((PACK / stage["page"]).read_text())
            published[stage["id"]] = parser.ids
        for _, result in self._captures.values():
            for test in result["tests"]:
                for diagnostic in test["diagnostics"]:
                    self.assertIn(
                        diagnostic["lesson"]["anchor"],
                        published[diagnostic["lesson"]["stage_id"]],
                    )

    def test_preview_only_publishes_assets(self):
        env = dict(os.environ, PYTHONDONTWRITEBYTECODE="1")
        process = subprocess.Popen(
            [
                sys.executable,
                str(ROOT / "tools/serve_lessons.py"),
                str(PACK),
                "--stage",
                "s02",
            ],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            env=env,
        )
        try:
            url = process.stdout.readline().strip()
            with urlopen(url, timeout=3) as response:
                self.assertEqual(response.status, 200)
                html = response.read().decode()
                self.assertIn(
                    "default-src 'none'", response.headers["Content-Security-Policy"]
                )
            links = []

            class Links(HTMLParser):
                def handle_starttag(self, tag, attrs):
                    for key, value in attrs:
                        if key in ("src", "href"):
                            links.append(value)

            Links().feed(html)
            for link in links:
                with urlopen(urljoin(url, link), timeout=3) as response:
                    self.assertEqual(response.status, 200)
            for path in (
                "../solutions/python/s05/main.py",
                "../pack.json",
                "../../",
                "../pages/../solutions/python/s05/main.py",
            ):
                with self.assertRaises(HTTPError) as error:
                    urlopen(urljoin(url, path), timeout=3)
                self.assertEqual(error.exception.code, 404)
            with self.assertRaises(HTTPError) as error:
                urlopen(Request(url, headers={"Host": "untrusted.example"}), timeout=3)
            self.assertEqual(error.exception.code, 403)
        finally:
            process.terminate()
            process.communicate(timeout=3)


if __name__ == "__main__":
    unittest.main(verbosity=2)
