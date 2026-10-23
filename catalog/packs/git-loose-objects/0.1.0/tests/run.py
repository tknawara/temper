"""Language-independent process tests. Never imports the learner implementation."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import signal
import subprocess
import tempfile
import time
import zlib
from diagnostics import Failure, equal_bytes, fact, require

CASES = {}


def native(value):
    """Decode native JSON without changing the bytes passed to the child."""
    if isinstance(value, str):
        return value
    if (
        not isinstance(value, dict)
        or set(value) != {"unix_bytes"}
        or not isinstance(value["unix_bytes"], list)
        or any(
            type(byte) is not int or not 0 <= byte <= 255
            for byte in value["unix_bytes"]
        )
    ):
        raise ValueError("Invalid native JSON value")
    return os.fsdecode(bytes(value["unix_bytes"]))


def case(stage, identifier):
    def register(function):
        CASES[identifier] = (stage, function)
        return function

    return register


def raw_blob(payload):
    return b"blob " + str(len(payload)).encode("ascii") + b"\0" + payload


def oid_of(payload):
    return hashlib.sha1(raw_blob(payload)).hexdigest()


class Candidate:
    def __init__(self, argv, directory):
        self.argv = argv
        self.directory = Path(directory)
        self.home = self.directory / "private-home"
        self.home.mkdir()

    def call(self, *args, data=b"", code=0):
        env = {
            "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
            "HOME": str(self.home),
            "TMPDIR": str(self.directory),
            "LC_ALL": "C",
            "TZ": "UTC",
            "PYTHONDONTWRITEBYTECODE": "1",
        }
        process = subprocess.Popen(
            self.argv + list(args),
            cwd=self.directory,
            env=env,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            start_new_session=True,
        )
        try:
            stdout, stderr = process.communicate(data, timeout=3)
        except subprocess.TimeoutExpired:
            os.killpg(process.pid, signal.SIGKILL)
            process.communicate()
            raise Failure(
                fact(
                    "timeout",
                    "The command did not finish",
                    "The test stopped the candidate after its time budget.",
                    "finish within 3 seconds",
                    "still running",
                    "Check input termination and loops before increasing the time budget.",
                )
            )
        if process.returncode != code:
            diagnostic = fact(
                "exit-status",
                "The command returned an unexpected exit status",
                f"Command arguments: {list(args)!r}. Stderr excerpt: {stderr[:300]!r}",
                code,
                process.returncode,
                "Check the command's supported arguments and error path in this stage's contract.",
            )
            raise Failure(diagnostic)
        if code == 1:
            require(
                bool(stderr),
                "missing-stderr",
                "The rejected input has no explanation",
                "nonempty stderr",
                "empty stderr",
                "Write a concise explanation to stderr when rejecting invalid input.",
            )
            equal_bytes(
                stdout,
                b"",
                "The rejected input emitted output",
                "Validate the entire object before writing payload bytes to stdout.",
            )
        return stdout

    def object_path(self, oid):
        return self.directory / ".git" / "objects" / oid[:2] / oid[2:]

    def seed(self, raw, oid=None, encoded=None):
        oid = oid or hashlib.sha1(raw).hexdigest()
        path = self.object_path(oid)
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(zlib.compress(raw) if encoded is None else encoded)
        return oid


@case("s01", "init-layout")
def init_layout(c):
    c.call("init")
    require(
        (c.directory / ".git/objects").is_dir(),
        "init-layout",
        "The object directory is missing",
        ".git/objects directory",
        "not a directory",
        "Create the repository metadata directories during init.",
    )
    require(
        (c.directory / ".git/refs/heads").is_dir(),
        "init-layout",
        "The branch directory is missing",
        ".git/refs/heads directory",
        "not a directory",
        "Create the branch-reference directory during init.",
    )
    equal_bytes(
        (c.directory / ".git/HEAD").read_bytes(),
        b"ref: refs/heads/main\n",
        "HEAD does not name the initial branch",
        "Write the symbolic reference to main with a single final LF.",
    )


@case("s01", "init-preserves-existing")
def init_preserves(c):
    c.call("init")
    (c.directory / ".git/HEAD").write_bytes(b"ref: refs/heads/work\n")
    oid = c.seed(raw_blob(b"existing"))
    before = c.object_path(oid).read_bytes()
    c.call("init")
    equal_bytes(
        (c.directory / ".git/HEAD").read_bytes(),
        b"ref: refs/heads/work\n",
        "A second init changed HEAD",
        "Create a default HEAD only when it is absent.",
    )
    equal_bytes(
        c.object_path(oid).read_bytes(),
        before,
        "A second init changed an object",
        "Initialization must preserve existing object data.",
    )


@case("s02", "hash-empty")
def hash_empty(c):
    equal_bytes(
        c.call("hash-object", "--stdin"),
        b"e69de29bb2d1d6434b8b29ae775ad8c2e48c5391\n",
        "The empty blob identifier differs",
        "Even an empty payload has a blob header in the bytes being hashed.",
    )


@case("s02", "hash-binary")
def hash_binary(c):
    payload = b"\0\xff\r\n\x80" + bytes(range(256))
    equal_bytes(
        c.call("hash-object", "--stdin", data=payload),
        oid_of(payload).encode() + b"\n",
        "The binary blob identifier differs",
        "Preserve every input byte and include the type, byte length and NUL delimiter in the hash.",
    )


@case("s02", "hash-no-side-effects")
def hash_no_side_effects(c):
    before = set(c.directory.rglob("*"))
    c.call("hash-object", "--stdin", data=b"hello")
    added = sorted(
        str(p.relative_to(c.directory)) for p in set(c.directory.rglob("*")) - before
    )
    require(
        not added,
        "hash-side-effects",
        "Hash-only mode created files",
        "no new filesystem entries",
        added,
        "Keep the non-writing hash command independent from repository initialization and storage.",
    )


@case("s03", "write-format")
def write_format(c):
    c.call("init")
    payload = b"stored\0\xff"
    oid = oid_of(payload)
    equal_bytes(
        c.call("hash-object", "-w", "--stdin", data=payload),
        oid.encode() + b"\n",
        "The written object identifier differs",
        "Compute the identifier from the uncompressed header and payload.",
    )
    try:
        decoded = zlib.decompress(c.object_path(oid).read_bytes())
    except zlib.error as error:
        raise Failure(
            fact(
                "compression",
                "The stored object is not a zlib stream",
                str(error),
                "zlib-compressed complete object",
                "decompression failed",
                "Compress both the object header and its payload using zlib.",
            )
        )
    equal_bytes(
        decoded,
        raw_blob(payload),
        "The stored representation differs",
        "Store the complete raw object, including its header, inside the zlib stream.",
    )


@case("s03", "write-idempotent")
def write_idempotent(c):
    c.call("init")
    payload = b"existing object"
    oid = c.seed(raw_blob(payload), encoded=zlib.compress(raw_blob(payload), level=0))
    before = c.object_path(oid).read_bytes()
    c.call("hash-object", "-w", "--stdin", data=payload)
    equal_bytes(
        c.object_path(oid).read_bytes(),
        before,
        "An existing object was replaced",
        "Preserve existing object files even if your compressor would choose different bytes.",
    )


@case("s03", "write-needs-repo")
def write_needs_repo(c):
    c.call("hash-object", "-w", "--stdin", data=b"x", code=1)
    require(
        not (c.directory / ".git").exists(),
        "implicit-init",
        "Writing implicitly created a repository",
        "missing repository remains missing",
        ".git exists",
        "Reject writing outside an initialized repository without creating metadata.",
    )


@case("s04", "read-binary")
def read_binary(c):
    payload = b"no final newline\0\xff\r\nX"
    oid = c.seed(raw_blob(payload))
    equal_bytes(
        c.call("cat-file", "-p", oid),
        payload,
        "Reading changed the blob bytes",
        "Write only the payload using binary output; do not append a newline.",
    )


@case("s04", "read-empty")
def read_empty(c):
    oid = c.seed(raw_blob(b""))
    equal_bytes(
        c.call("cat-file", "-p", oid),
        b"",
        "The empty blob produced output",
        "An empty blob must produce zero stdout bytes.",
    )


@case("s04", "read-missing")
def read_missing(c):
    c.call("cat-file", "-p", "0" * 40, code=1)


@case("s04", "read-invalid-oid")
def read_invalid_oid(c):
    for invalid in ("../HEAD", "abc", "G" * 40, "A" * 40, b"\xff"):
        c.call("cat-file", "-p", invalid, code=1)


@case("s05", "reject-hash-mismatch")
def reject_hash(c):
    oid = c.seed(raw_blob(b"changed"), oid=oid_of(b"original"))
    c.call("cat-file", "-p", oid, code=1)


@case("s05", "reject-length-mismatch")
def reject_length(c):
    oid = c.seed(b"blob 99\0small")
    c.call("cat-file", "-p", oid, code=1)


@case("s05", "reject-type")
def reject_type(c):
    for raw in (b"tree 1\0x", b"blob 01\0x", b"blob +1\0x", b"blob 1x"):
        oid = c.seed(raw)
        c.call("cat-file", "-p", oid, code=1)


@case("s05", "reject-truncated-zlib")
def reject_truncated(c):
    raw = raw_blob(b"some payload")
    oid = c.seed(raw, encoded=zlib.compress(raw)[:-2])
    c.call("cat-file", "-p", oid, code=1)


@case("s05", "reject-zlib-tail")
def reject_tail(c):
    raw = raw_blob(b"some payload")
    for tail in (b"unexpected", zlib.compress(raw_blob(b"second stream"))):
        oid = c.seed(raw, encoded=zlib.compress(raw) + tail)
        c.call("cat-file", "-p", oid, code=1)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--request", required=True)
    parser.add_argument("--result", required=True)
    args = parser.parse_args()
    request = json.loads(Path(args.request).read_text())
    request["run_dir"] = native(request["run_dir"])
    request["candidate_argv"] = [
        native(argument) for argument in request["candidate_argv"]
    ]
    start = time.monotonic()
    expected = request["test_ids"]
    if (
        not expected
        or len(set(expected)) != len(expected)
        or any(t not in CASES for t in expected)
    ):
        raise SystemExit("Invalid or empty test selection")
    results = []
    for identifier in expected:
        stage, function = CASES[identifier]
        if stage not in request["stage_ids"]:
            raise SystemExit("Stage identity mismatch")
        with tempfile.TemporaryDirectory(
            prefix="case-", dir=request["run_dir"]
        ) as directory:
            try:
                function(Candidate(request["candidate_argv"], directory))
                status, message, diagnostics = "pass", "", []
            except Failure as error:
                error.diagnostic["lesson"]["stage_id"] = stage
                status, message, diagnostics = "fail", str(error), [error.diagnostic]
            except FileNotFoundError as error:
                name = str(error.filename)
                if Path(name).is_relative_to(directory):
                    name = str(Path(name).relative_to(directory))
                diagnostic = fact(
                    "missing-file",
                    "An expected repository file is missing",
                    "The command finished, but the required filesystem result is absent.",
                    name,
                    "file does not exist",
                    "Check the path construction and write step in the stage specification.",
                )
                diagnostic["lesson"]["stage_id"] = stage
                status, message, diagnostics = "fail", diagnostic["title"], [diagnostic]
            except Exception as error:
                diagnostic = fact(
                    "tester-error",
                    "The exercise tester failed",
                    f"{type(error).__name__}: {error}",
                    "a valid test observation",
                    "tester exception",
                    "Repair or report the test harness; this is not a learner-code diagnosis.",
                )
                diagnostic["lesson"]["stage_id"] = stage
                status, message, diagnostics = (
                    "error",
                    diagnostic["title"],
                    [diagnostic],
                )
        results.append(
            dict(
                id=identifier,
                stage_id=stage,
                status=status,
                message=message,
                diagnostics=diagnostics,
            )
        )
    overall = (
        "error"
        if any(t["status"] == "error" for t in results)
        else "fail"
        if any(t["status"] == "fail" for t in results)
        else "pass"
    )
    result = {
        "schema_version": 1,
        "run_id": request["run_id"],
        "pack_digest": request["pack_digest"],
        "candidate_digest": request["candidate_digest"],
        "stage_ids": request["stage_ids"],
        "status": overall,
        "tests": results,
        "duration_ms": round((time.monotonic() - start) * 1000),
    }
    Path(args.result).write_text(json.dumps(result, indent=2) + "\n")
    return 0  # A test failure is data; a broken tester is a nonzero process exit.


if __name__ == "__main__":
    raise SystemExit(main())
