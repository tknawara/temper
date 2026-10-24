"""Check actual lesson links and publication boundaries; pedagogy needs review."""

from html.parser import HTMLParser
import json
from pathlib import Path
import sys
from urllib.parse import unquote, urlsplit
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]


class Page(HTMLParser):
    def __init__(self, file):
        super().__init__()
        self.file = file
        self.ids = set()
        self.references = []

    def handle_starttag(self, tag, attributes):
        values = dict(attributes)
        if tag in {"script", "iframe", "object", "embed", "form"}:
            raise ValueError(f"Active content in {self.file}: {tag}")
        if any(name.lower().startswith("on") for name in values):
            raise ValueError(f"Event handler in {self.file}")
        identifier = values.get("id")
        if identifier is not None:
            if identifier in self.ids:
                raise ValueError(f"Ambiguous fragment {identifier} in {self.file}")
            self.ids.add(identifier)
        self.references.extend(
            values[name] for name in ("href", "src") if name in values
        )


def main():
    manifest = json.loads((ROOT / "pack.json").read_text())
    pages = {}
    for stage in manifest["stages"]:
        path = (ROOT / stage["page"]).resolve()
        page = Page(path)
        page.feed(path.read_text())
        if not {"contract", "protocol"} <= page.ids:
            raise ValueError(f"Diagnostic anchors unavailable in {path}")
        pages[path] = page
    for path, page in pages.items():
        for reference in page.references:
            url = urlsplit(reference)
            if url.scheme or url.netloc or url.query:
                raise ValueError(f"Nonlocal lesson reference in {path}: {reference}")
            destination = (
                (path.parent / unquote(url.path)).resolve() if url.path else path
            )
            if not destination.is_relative_to(ROOT):
                raise ValueError(f"Reference leaves pack: {reference}")
            if destination.relative_to(ROOT).parts[0] not in {"pages", "diagrams"}:
                raise ValueError(f"Reference exposes private pack content: {reference}")
            if not destination.is_file():
                raise ValueError(f"Missing lesson asset: {destination}")
            if url.fragment:
                if destination in pages:
                    identifiers = pages[destination].ids
                elif destination.suffix == ".svg":
                    identifiers = {
                        item.get("id") for item in ET.parse(destination).iter()
                    }
                else:
                    raise ValueError(f"Unsupported fragment target: {reference}")
                if unquote(url.fragment) not in identifiers:
                    raise ValueError(f"Broken lesson fragment: {reference}")
    for stage in manifest["stages"]:
        diagram = ROOT / stage["diagram"]
        svg = ET.parse(diagram).getroot()
        identifiers = {node.get("id") for node in svg.iter()}
        for identifier in svg.get("aria-labelledby", "").split():
            if identifier not in identifiers:
                raise ValueError(
                    f"Broken accessible SVG reference: {diagram}#{identifier}"
                )
        for node in svg.iter():
            if node.tag.rsplit("}", 1)[-1] in {"script", "foreignObject", "image"}:
                raise ValueError(f"Active or external SVG content: {diagram}")
            for name, value in node.attrib.items():
                if name.lower().startswith("on"):
                    raise ValueError(f"SVG event handler: {diagram}")
                if name.rsplit("}", 1)[-1] == "href" and (
                    not value.startswith("#") or value[1:] not in identifiers
                ):
                    raise ValueError(
                        f"External or broken SVG reference: {diagram}: {value}"
                    )
    print(
        json.dumps(
            {
                "status": "pass",
                "scope": "Resolved offline lesson/diagram references and public/private asset boundary; visual and teaching review are separate.",
            }
        )
    )


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, ET.ParseError) as error:
        print(json.dumps({"status": "fail", "error": str(error)}))
        sys.exit(1)
