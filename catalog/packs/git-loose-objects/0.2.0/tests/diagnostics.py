"""Small example author SDK. Every learner failure carries renderable evidence."""

import base64
import hashlib


class Failure(Exception):
    def __init__(self, diagnostic):
        super().__init__(diagnostic["title"])
        self.diagnostic = diagnostic


def source(identifier, name, content, encoding="utf8"):
    raw = content.encode("utf-8") if isinstance(content, str) else content
    return {
        "id": identifier,
        "name": name,
        "encoding": encoding,
        "content": raw.decode("utf-8")
        if encoding == "utf8"
        else base64.b64encode(raw).decode("ascii"),
        "sha256": hashlib.sha256(raw).hexdigest(),
    }


def fact(code, title, explanation, expected, actual, help_text):
    evidence = f"Expected: {expected}\nActual:   {actual}\n"
    start = len(f"Expected: {expected}\nActual:   ".encode())
    return {
        "code": "temper::git::" + code,
        "severity": "error",
        "title": title,
        "explanation": explanation,
        "sources": [source("facts", "Observed behaviour", evidence)],
        "labels": [
            {
                "source_id": "facts",
                "start": start,
                "end": start + len(str(actual).encode()),
                "role": "primary",
                "message": "This observation does not meet the contract",
            }
        ],
        "help": [help_text],
        "lesson": {"stage_id": "", "anchor": "contract"},
    }


def require(condition, code, title, expected, actual, help_text):
    if not condition:
        raise Failure(
            fact(
                code,
                title,
                "The test observed a different result from the stage specification.",
                expected,
                actual,
                help_text,
            )
        )


def equal_bytes(actual, expected, title, help_text):
    if actual == expected:
        return
    offset = next(
        (i for i, (a, b) in enumerate(zip(actual, expected)) if a != b),
        min(len(actual), len(expected)),
    )
    raise Failure(
        {
            "code": "temper::git::byte-mismatch",
            "severity": "error",
            "title": title,
            "explanation": f"The first difference is at byte offset {offset}; expected {len(expected)} bytes, received {len(actual)}.",
            "sources": [
                source("expected", "Expected bytes", expected, "base64"),
                source("actual", "Actual bytes", actual, "base64"),
            ],
            "labels": [
                {
                    "source_id": "actual",
                    "start": offset,
                    "end": min(offset + 1, len(actual)),
                    "role": "primary",
                    "message": "First mismatch or early end of output",
                },
                {
                    "source_id": "expected",
                    "start": offset,
                    "end": min(offset + 1, len(expected)),
                    "role": "secondary",
                    "message": "Required byte or end of output",
                },
            ],
            "help": [help_text],
            "lesson": {"stage_id": "", "anchor": "contract"},
        }
    )
