"""Bounded AST checks; human review remains required for semantic quality."""

from __future__ import annotations

import datetime
import json
import re
import tomllib
from pathlib import Path
from typing import Iterator

from tree_sitter import Language, Node, Parser
import tree_sitter_rust

from common import ROOT, capture

ALLOWED = {
    "temper-core": set(),
    "temper-protocol": {"temper-core"},
    "temper-runtime": {"temper-core", "temper-protocol"},
    "temper-cli": {"temper-core", "temper-protocol", "temper-runtime"},
}


def walk(node: Node) -> Iterator[Node]:
    yield node
    for child in node.named_children:
        yield from walk(child)


def text(node: Node, source: bytes) -> str:
    return source[node.start_byte : node.end_byte].decode()


def production(node: Node, source: bytes) -> bool:
    current = node
    while current.parent is not None:
        previous = current.prev_named_sibling
        while previous is not None and previous.type in (
            "attribute_item",
            "line_comment",
            "block_comment",
        ):
            if previous.type == "attribute_item" and re.search(
                r"cfg\s*\(\s*test\s*\)", text(previous, source)
            ):
                return False
            previous = previous.prev_named_sibling
        current = current.parent
    return True


def syntax(path: Path) -> tuple[bytes, Node, list[str]]:
    source = path.read_bytes()
    parser = Parser(Language(tree_sitter_rust.language()))
    root = parser.parse(source).root_node
    macros = [
        node
        for node in walk(root)
        if node.type == "macro_invocation" and text(node, source).startswith("verus!")
    ]
    # Tree-sitter treats macro input as opaque tokens. Inspect the real Rust
    # items inside Verus's outer wrapper; proof syntax still requires review.
    if macros:
        expanded = bytearray(source)
        for node in macros:
            body = next(
                child for child in node.named_children if child.type == "token_tree"
            )
            for index in list(range(node.start_byte, body.start_byte + 1)) + [
                body.end_byte - 1
            ]:
                if expanded[index] != 10:
                    expanded[index] = 32
        root = parser.parse(bytes(expanded)).root_node
    errors = [
        f"{path.relative_to(ROOT)}:{node.start_point.row + 1}"
        for node in walk(root)
        if node.type == "ERROR" or node.is_missing
    ]
    if errors and not macros:
        raise ValueError("Rust AST parse failed: " + ", ".join(errors))
    return source, root, errors


def exceptions() -> dict[tuple[str, str], dict[str, str]]:
    path = ROOT / "quality-exceptions.toml"
    if not path.exists():
        return {}
    entries = tomllib.loads(path.read_text()).get("exception", [])
    result = {}
    for entry in entries:
        if not all(
            entry.get(field)
            for field in ("path", "rule", "reason", "owner", "review_date")
        ):
            raise ValueError(
                "quality exception lacks path/rule/reason/owner/review_date"
            )
        date = datetime.date.fromisoformat(str(entry["review_date"]))
        if date < datetime.datetime.now(datetime.timezone.utc).date():
            raise ValueError(f"expired quality exception: {entry}")
        key = (entry["path"], entry["rule"])
        if key in result:
            raise ValueError("duplicate quality exception")
        result[key] = entry
    return result


def structure() -> dict[str, object]:
    metadata = json.loads(
        capture(["cargo", "metadata", "--no-deps", "--locked", "--format-version", "1"])
    )
    for package in metadata["packages"]:
        name = package["name"]
        if name not in ALLOWED:
            raise ValueError(f"unreviewed workspace crate: {name}")
        dependencies = {
            dep["name"]
            for dep in package["dependencies"]
            if dep["name"].startswith("temper-")
        }
        if not dependencies.issubset(ALLOWED[name]):
            raise ValueError(f"dependency direction violation: {name}: {dependencies}")
    allowances = exceptions()
    failures, report = [], []
    for path in sorted((ROOT / "crates").rglob("*.rs")):
        if "tests" in path.parts or path.name == "tests.rs":
            continue
        source, root, errors = syntax(path)
        lines = source.decode().splitlines()
        ignored = set()
        for node in walk(root):
            if node.type in ("line_comment", "block_comment") or not production(
                node, source
            ):
                ignored.update(range(node.start_point.row, node.end_point.row + 1))
        substantive = {
            index
            for index, line in enumerate(lines)
            if line.strip() and index not in ignored
        }
        relative = path.relative_to(ROOT).as_posix()
        functions = []
        for node in walk(root):
            if node.type != "function_item" or not production(node, source):
                continue
            count = len(
                substantive.intersection(
                    range(node.start_point.row, node.end_point.row + 1)
                )
            )
            name = node.child_by_field_name("name")
            functions.append(
                {
                    "name": text(name, source) if name else "anonymous",
                    "line": node.start_point.row + 1,
                    "lines": count,
                }
            )
            if count > 100 and (relative, "function-lines") not in allowances:
                failures.append(
                    f"{relative}:{node.start_point.row + 1}: function has {count} substantive lines (maximum 100)"
                )
        if len(substantive) > 600 and (relative, "file-lines") not in allowances:
            failures.append(
                f"{relative}: {len(substantive)} substantive lines (maximum 600)"
            )
        report.append(
            {
                "path": relative,
                "lines": len(substantive),
                "review_warning": len(substantive) > 400,
                "functions": functions,
                "verus_syntax_review": errors,
            }
        )
    if failures:
        raise ValueError("\n".join(failures))
    return {
        "modules": report,
        "exceptions": list(allowances.values()),
        "limits": "AST counts and dependency graph do not establish cohesion or abstraction quality; candidate-bound review required",
    }


def types() -> dict[str, object]:
    inventory, failures = [], []
    for path in sorted((ROOT / "crates").rglob("*.rs")):
        source, root, errors = syntax(path)
        for node in walk(root):
            if not production(node, source):
                continue
            public = any(
                child.type == "visibility_modifier" for child in node.named_children
            )
            if not public or node.type not in (
                "function_item",
                "struct_item",
                "enum_item",
                "type_item",
                "field_declaration",
            ):
                continue
            name = node.child_by_field_name("name")
            label = text(name, source) if name else "unnamed"
            declared_type = node.child_by_field_name("type")
            typename = text(declared_type, source) if declared_type else None
            location = f"{path.relative_to(ROOT)}:{node.start_point.row + 1}"
            if node.type == "type_item" and typename in (
                "String",
                "str",
                "u64",
                "usize",
                "i64",
            ):
                failures.append(
                    f"{location}: public primitive alias {label} does not enforce an invariant"
                )
            if (
                node.type == "field_declaration"
                and typename == "String"
                and label
                in {
                    "pack_id",
                    "stage_id",
                    "run_id",
                    "submission_id",
                    "pack_digest",
                    "candidate_digest",
                    "git_object_id",
                    "artifact_digest",
                }
            ):
                failures.append(f"{location}: identity field {label} leaks String")
            inventory.append(
                {
                    "location": location,
                    "kind": node.type,
                    "name": label,
                    "type": typename,
                    "verus_syntax_review": errors,
                }
            )
    if failures:
        raise ValueError("\n".join(failures))
    return {
        "public_items": inventory,
        "limits": "AST checks catch primitive aliases and identity leakage, not semantic domain correctness, constructor validation, unit confusion, naming or abstraction quality; candidate-bound review required",
    }
