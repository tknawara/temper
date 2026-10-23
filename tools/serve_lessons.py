#!/usr/bin/env python3
"""Read-only, loopback-only author preview. Does not manage learner progress."""

import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import mimetypes
from pathlib import Path
import secrets
import sys
from urllib.parse import unquote, urlsplit

from catalog_tool import load_pack


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("pack", type=Path)
    p.add_argument("--stage", default="s01")
    args = p.parse_args()
    pack = args.pack.resolve()
    manifest = load_pack(pack)
    stage = next((s for s in manifest["stages"] if s["id"] == args.stage), None)
    if stage is None:
        raise ValueError("Unknown stage")
    token = secrets.token_urlsafe(24)
    allow = {}
    for folder in ("pages", "diagrams"):
        for path in (pack / folder).rglob("*"):
            if path.is_file() and path.suffix in (".html", ".css", ".svg"):
                allow[path.relative_to(pack).as_posix()] = path

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            host = self.headers.get("Host", "")
            if host not in (
                f"127.0.0.1:{self.server.server_port}",
                f"localhost:{self.server.server_port}",
            ):
                self.send_error(403)
                return
            path = unquote(urlsplit(self.path).path)
            prefix = "/" + token + "/"
            relative = path[len(prefix) :] if path.startswith(prefix) else ""
            target = allow.get(relative)
            if target is None or ".." in Path(relative).parts:
                self.send_error(404)
                return
            data = target.read_bytes()
            self.send_response(200)
            mime = mimetypes.guess_type(target.name)[0] or "application/octet-stream"
            self.send_header("Content-Type", mime + "; charset=utf-8")
            self.send_header("Content-Length", str(len(data)))
            self.send_header(
                "Content-Security-Policy",
                "default-src 'none'; img-src 'self'; style-src 'self'; base-uri 'none'; frame-ancestors 'none'",
            )
            self.send_header("X-Content-Type-Options", "nosniff")
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(data)

        def log_message(self, *args):
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    print(f"http://localhost:{server.server_port}/{token}/{stage['page']}", flush=True)
    print("Author preview only. Ctrl-C stops the server.", file=sys.stderr, flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        server.server_close()


if __name__ == "__main__":
    main()
