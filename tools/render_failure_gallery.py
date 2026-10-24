#!/usr/bin/env python3
"""Render actual qualification failures for author review; not the CLI renderer."""

import argparse
import base64
from html import escape
from pathlib import Path
import catalog_tool as catalog

STYLE = """
:root {
  color-scheme: light dark;
  --bg:#f5f6f1; --fg:#1b352b; --surface:#fff; --border:#d9e3d8;
  --eyebrow:#3b6b56; --muted:#54695e; --footer:#62746a; --link:#247257;
  --code-bg:#11271f; --code-fg:#d8ece2; --mark-bg:#7b3e25; --mark-fg:#ffe2c9;
  --label:#875133; --help-bg:#f0f7f1; --help-border:#409570; --shadow:#1b352b05;
}
@media (prefers-color-scheme:dark) {
  :root {
    --bg:#17181c; --fg:#e3e5e8; --surface:#22252d; --border:#4e5564;
    --eyebrow:#b7bbc6; --muted:#b7bbc6; --footer:#b7bbc6; --link:#9bbcff;
    --code-bg:#14161b; --code-fg:#d4dae5; --label:#d4b078; --help-bg:#22252d;
    --mark-bg:#433829; --mark-fg:#e8c791; --help-border:#9bbcff; --shadow:#0003;
  }
}
*{box-sizing:border-box}
body{margin:0;background:var(--bg);color:var(--fg);font:16px/1.65 system-ui,sans-serif}
main{max-width:960px;margin:auto;padding:54px 24px}
header{padding:0 0 26px}
h1{font:52px/1.1 Georgia,serif;letter-spacing:-1px;margin:16px 0}
h2{font-size:24px;line-height:1.3;margin:10px 0}
h3{font-size:13px;text-transform:uppercase;letter-spacing:.06em;margin:22px 0 8px}
.eyebrow,.code{font:12px/1.6 monospace;color:var(--eyebrow)}
.eyebrow{letter-spacing:.14em;text-transform:uppercase}
.intro{color:var(--muted);max-width:720px}
article{padding:32px;border:1px solid var(--border);border-radius:16px;background:var(--surface);margin:24px 0;box-shadow:0 3px 15px var(--shadow);overflow-wrap:anywhere}
pre{background:var(--code-bg);color:var(--code-fg);padding:18px;border-radius:9px;font:14px/1.8 monospace;white-space:pre-wrap;overflow-wrap:anywhere}
mark{color:var(--mark-fg);background:var(--mark-bg);border-radius:3px;padding:2px}
.label{font:12px/1.6 monospace;color:var(--label)}
.help{border-left:3px solid var(--help-border);padding:12px 20px;background:var(--help-bg);margin-top:25px}
.help ul{padding-left:20px;margin:8px 0}
footer{font:12px/1.6 monospace;margin-top:22px;color:var(--footer)}
a{color:var(--link)}
a:focus-visible{outline:2px solid var(--link);outline-offset:3px;border-radius:2px}
@media(max-width:600px){h1{font-size:38px}article{padding:20px}main{padding:30px 16px}}
"""


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pack", type=Path, required=True)
    parser.add_argument("--evidence", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    pack = args.pack.resolve()
    output = args.output.resolve()
    if output.is_relative_to(pack):
        parser.error("gallery output must be outside the immutable pack")
    manifest = catalog.load_pack(pack)
    pack_digest = catalog.digest_tree(pack)
    pages = {stage["id"]: stage["page"] for stage in manifest["stages"]}
    cards = []
    for file in sorted(args.evidence.glob("mutant-*/result.json")):
        result = catalog.read_json(file)
        request = catalog.read_json(file.with_name("request.json"))
        if request["pack_digest"] != pack_digest:
            raise ValueError(f"evidence does not belong to this exact pack: {file}")
        catalog.validate_result(result, request, manifest)
        test = next(
            (test for test in result["tests"] if test["status"] == "fail"), None
        )
        if test is None:
            raise ValueError(f"mutant has no learner failure: {file}")
        diagnostic = test["diagnostics"][0]
        snippets = []
        for source in diagnostic["sources"]:
            raw = (
                source["content"].encode()
                if source["encoding"] == "utf8"
                else base64.b64decode(source["content"])
            )
            labels = [
                label
                for label in diagnostic["labels"]
                if label["source_id"] == source["id"]
            ]
            # Byte cells keep offsets faithful even for arbitrary binary data.
            if source["encoding"] == "base64":
                cells = []
                for i, b in enumerate(raw):
                    hit = any(label["start"] <= i < label["end"] for label in labels)
                    cells.append(
                        ("<mark>" if hit else "")
                        + f"{b:02x}"
                        + ("</mark>" if hit else "")
                    )
                if any(label["start"] == label["end"] == len(raw) for label in labels):
                    cells.append("<mark>EOF</mark>")
                body = " ".join(cells) or "∅ (empty)"
            else:
                body = escape(raw.decode())
            annotation = "".join(
                f'<p class="label">Bytes {label["start"]}–{label["end"]} · {escape(label["message"])}</p>'
                for label in labels
            )
            snippets.append(
                f"<h3>{escape(source['name'])}</h3><pre>{body}</pre>{annotation}"
            )
        help_html = "".join(f"<li>{escape(h)}</li>" for h in diagnostic["help"])
        lesson = (
            (pack / pages[test["stage_id"]]).as_uri()
            + "#"
            + diagnostic["lesson"]["anchor"]
        )
        cards.append(
            f'<article><div class="code">{escape(diagnostic["code"])}</div><h2>{escape(diagnostic["title"])}</h2><p>{escape(diagnostic["explanation"])}</p>{"".join(snippets)}<div class="help"><strong>Try this</strong><ul>{help_html}</ul></div><footer>{escape(file.parent.name)} · {escape(test["id"])} · <a href="{lesson}">Read the concept →</a></footer></article>'
        )
    if not cards:
        raise ValueError(
            "no actual mutant results found in the qualification directory"
        )
    html = (
        """<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Temper · diagnostic evidence</title><style>"""
        + STYLE
        + """</style><main><header><div class="eyebrow">Temper / Author review</div><h1>A failure should teach.</h1><p class="intro">These are actual observations from deliberately broken implementations of the selected pack. The harness supplied structured evidence and byte spans; this author review gallery renders those captured results. Temper separately renders the same diagnostic contract in the terminal.</p></header>"""
        + "".join(cards)
        + "</main></html>"
    )
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(html)
    print(f"Wrote {output} from {len(cards)} actual mutant results")


if __name__ == "__main__":
    main()
