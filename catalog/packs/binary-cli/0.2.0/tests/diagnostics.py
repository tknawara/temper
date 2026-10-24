"""Semantic diagnostics with exact byte spans over captured evidence."""

import base64
import hashlib


class Failure(Exception):
    def __init__(self, diagnostic):
        self.diagnostic = diagnostic
        super().__init__(diagnostic["title"])


class InfrastructureError(Failure):
    """Launch, timeout, output-budget, or harness failure, never learner acceptance."""


def source(identifier, name, raw, encoding="base64"):
    if isinstance(raw, str):
        raw = raw.encode("utf-8")
    return dict(
        id=identifier,
        name=name,
        encoding=encoding,
        content=raw.decode("utf-8")
        if encoding == "utf8"
        else base64.b64encode(raw).decode("ascii"),
        sha256=hashlib.sha256(raw).hexdigest(),
    )


def fact(code, title, explanation, expected, actual, help_text):
    prefix = f"Expected: {expected}\nActual:   "
    raw = prefix + str(actual) + "\n"
    return dict(
        code="temper::bytepipe::" + code,
        severity="error",
        title=title,
        explanation=explanation,
        sources=[source("facts", "Observed facts", raw, "utf8")],
        labels=[
            dict(
                source_id="facts",
                start=len(prefix.encode()),
                end=len((prefix + str(actual)).encode()),
                role="primary",
                message="Observed value",
            )
        ],
        help=[help_text],
        lesson=dict(stage_id="", anchor="contract"),
    )


def require(condition, code, title, expected, actual, help_text):
    if not condition:
        raise Failure(
            fact(
                code,
                title,
                "This observation violates the stage acceptance contract.",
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
    # Each evidence source is a bounded excerpt. Labels are relative to it.
    begin = max(0, offset - 16)
    a = actual[begin : offset + 32]
    e = expected[begin : offset + 32]
    pos = offset - begin
    raise Failure(
        dict(
            code="temper::bytepipe::byte-mismatch",
            severity="error",
            title=title,
            explanation=f"First difference at stream byte offset {offset}; expected {len(expected)} bytes, observed {len(actual)}. Evidence excerpts begin at stream offset {begin}; labels are relative to each excerpt.",
            sources=[
                source("actual", f"Actual bytes, excerpt from offset {begin}", a),
                source("expected", f"Expected bytes, excerpt from offset {begin}", e),
            ],
            labels=[
                dict(
                    source_id="actual",
                    start=pos,
                    end=min(pos + 1, len(a)),
                    role="primary",
                    message="Different byte or early EOF",
                ),
                dict(
                    source_id="expected",
                    start=pos,
                    end=min(pos + 1, len(e)),
                    role="secondary",
                    message="Required byte or EOF",
                ),
            ],
            help=[help_text],
            lesson=dict(stage_id="", anchor="contract"),
        )
    )
