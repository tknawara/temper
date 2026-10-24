"""Calibrate execution error categories and bounded diagnostics separately."""

from pathlib import Path
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tests"))
from run import Candidate
from diagnostics import Failure, InfrastructureError, equal_bytes

with tempfile.TemporaryDirectory() as directory:
    probes = [
        (["/definitely/missing/bytepipe"], "launch-error"),
        ([sys.executable, "-c", "import time; time.sleep(10)"], "timeout"),
        (
            [sys.executable, "-c", 'import sys; sys.stdout.buffer.write(b"x"*140000)'],
            "output-limit",
        ),
    ]
    for argv, expected in probes:
        try:
            Candidate(argv, directory).call([])
        except InfrastructureError as e:
            assert e.diagnostic["code"] == "temper::bytepipe::" + expected
        else:
            raise AssertionError("Missing infrastructure error")
try:
    equal_bytes(
        b"x" * 65537 + b"Y", b"x" * 65537, "large mismatch", "Check the final byte."
    )
except Failure as e:
    assert all(len(s["content"]) < 256 for s in e.diagnostic["sources"])
    assert e.diagnostic["labels"][1]["start"] == e.diagnostic["labels"][1]["end"]
else:
    raise AssertionError("Missing byte mismatch")
print(
    "Launch, timeout, output-limit categories and large-output/EOF excerpt behavior passed. No sandbox guarantee is claimed."
)
