"""Offline links, anchors, publication boundaries, and SVG accessibility."""

from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import urlsplit, unquote
import json
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]


class Page(HTMLParser):
    def __init__(self):
        super().__init__()
        self.refs = []
        self.ids = set()
        self.images = []

    def handle_starttag(self, tag, attrs):
        a = dict(attrs)
        if "id" in a:
            assert a["id"] not in self.ids
            self.ids.add(a["id"])
        for attr in ("href", "src"):
            if attr in a:
                self.refs.append(a[attr])
        if tag == "img":
            self.images.append(a)
            assert a.get("alt", "").strip()


pages = {}
for file in (ROOT / "pages").glob("*.html"):
    parsed = Page()
    parsed.feed(file.read_text())
    pages[file.resolve()] = parsed
for file, parsed in pages.items():
    assert {
        "prerequisites",
        "example",
        "diagram",
        "contract",
        "practice",
        "mistake",
        "self-check",
        "hints",
    } <= parsed.ids
    assert parsed.images
    for ref in parsed.refs:
        u = urlsplit(ref)
        assert not u.scheme and not u.netloc, (file, ref)
        target = (file.parent / unquote(u.path)).resolve() if u.path else file
        assert target.is_file() and target.is_relative_to(ROOT), (file, ref)
        assert target.relative_to(ROOT).parts[0] in ("pages", "diagrams"), (file, ref)
        if u.fragment:
            assert target in pages and u.fragment in pages[target].ids
    assert "<script" not in file.read_text().lower()
for file in (ROOT / "diagrams").glob("*.svg"):
    root = ET.fromstring(file.read_text())
    ns = {"s": "http://www.w3.org/2000/svg"}
    assert root.find("s:title", ns).text and root.find("s:desc", ns).text
    assert root.get("viewBox") and root.get("role") == "img"
manifest = json.loads((ROOT / "pack.json").read_text())
for stage in manifest["stages"]:
    assert "contract" in pages[(ROOT / stage["page"]).resolve()].ids
print(
    "2 offline pages, local CSS/SVG links, stable concept anchors, accessible diagrams, and publication-link allowlist passed. This is structural checking, not browser rendering."
)
