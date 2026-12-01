#!/usr/bin/env python3
"""OpenAI-compatible retrieval proxy wiring Akashic (Mojo 1.2 DKB1, 0% GPU)
directly in front of local `llama-server` (default http://127.0.0.1:8890).

Listens on http://127.0.0.1:8891/v1 so Unsloth Studio, Daedalus, OpenCode, or
any OpenAI client automatically retrieves from your 9.7M-doc Akashic archive
before generating tokens, while keeping the static system prompt at index 0.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

# Akashic install dir holds the Mojo `dkb` binary and `packs/`. Override with
# AKASHIC_DIR, or pass --dkb / --packs.
AKASHIC_DIR = os.environ.get("AKASHIC_DIR") or os.path.expanduser("~/.akashic")
AKASHIC_BIN = os.path.join(AKASHIC_DIR, "dkb")
PACKS_DIR = os.path.join(AKASHIC_DIR, "packs")
UPSTREAM = "http://127.0.0.1:8890"


def query_akashic(query: str, top_k: int = 4) -> tuple[str, list[dict]]:
    """Run native Mojo Akashic binary search (0% GPU) and parse top-K snippets."""
    q = re.sub(r"\s+", " ", query).strip()[:240]
    if len(q) < 3:
        return ("", [])
    try:
        r = subprocess.run(
            [AKASHIC_BIN, "search", PACKS_DIR, str(top_k), q],
            capture_output=True,
            text=True,
            timeout=10,
        )
    except Exception:
        return ("", [])

    out = r.stdout
    meta = ""
    first_line = out.splitlines()[0] if out.splitlines() else ""
    if first_line.startswith("[DKB1-Mojo SEARCH]"):
        meta = first_line

    hits = []
    cur: dict | None = None
    for line in out.splitlines():
        m_hdr = re.match(r"^#\s*\d+\s*\[\s*score=\s*([\d.eE+-]+)\s*\|\s*doc_id=\s*(\d+)\s*\]\s*(.*)$", line.strip())
        if m_hdr:
            if cur:
                hits.append(cur)
            cur = {
                "score": float(m_hdr.group(1)),
                "doc_id": int(m_hdr.group(2)),
                "title": m_hdr.group(3).strip(),
                "pack_path": "",
                "pack": "",
                "source": "",
                "snippet": "",
            }
        elif cur is not None:
            s = line.strip()
            if s.startswith("pack:"):
                pp = s[5:].strip()
                cur["pack_path"] = pp
                cur["pack"] = pp.split("/")[-1]
            elif s.startswith("source:"):
                cur["source"] = s[7:].strip()
            elif s.startswith("snippet:"):
                cur["snippet"] = s[8:].strip()
    if cur:
        hits.append(cur)

    # Fetch richer body excerpt for top 2 hits via `dkb get`
    for h in hits[:2]:
        if h["pack_path"]:
            try:
                g = subprocess.run(
                    [AKASHIC_BIN, "get", h["pack_path"], str(h["doc_id"])],
                    capture_output=True, text=True, timeout=5,
                )
                if "BODY:\n" in g.stdout:
                    h["snippet"] = g.stdout.split("BODY:\n", 1)[1].strip()[:700]
            except Exception:
                pass
    return (meta, hits)


def build_akashic_context(query: str, top_k: int = 4) -> str:
    meta, hits = query_akashic(query, top_k=top_k)
    if not hits:
        return ""
    lines = [
        "[AKASHIC LOCAL MEMORY — Zero-GPU Mojo DKB1 Retrieval]",
        f"Query stats: {meta or '9.7M local docs'}",
        "Use the verified local passages below when relevant (do not invent facts outside them):",
    ]
    for i, h in enumerate(hits, 1):
        lines.append(f"[{i}] ({h['pack']} #{h['doc_id']}, score={h['score']:.1f}) {h['title']}")
        lines.append(f"    {h['snippet']}")
    return "\n".join(lines)


def inject_context(payload: dict, top_k: int) -> dict:
    msgs = payload.get("messages")
    if not isinstance(msgs, list) or not msgs:
        return payload

    # Extract latest user text
    last_user_idx = -1
    user_text = ""
    for idx in range(len(msgs) - 1, -1, -1):
        m = msgs[idx]
        if isinstance(m, dict) and m.get("role") == "user":
            c = m.get("content", "")
            if isinstance(c, str):
                user_text = c
            elif isinstance(c, list):
                user_text = " ".join(p.get("text", "") for p in c if isinstance(p, dict))
            last_user_idx = idx
            break

    if last_user_idx < 0 or not user_text.strip():
        return payload

    ctx = build_akashic_context(user_text, top_k=top_k)
    if not ctx:
        print("[akashic-proxy] 0 hits for query", flush=True)
        return payload

    print(f"[akashic-proxy] injected {len(ctx)} chars of Akashic context", flush=True)

    # Keep any static system prompt untouched at index 0; attach retrieved context cleanly before the final user message
    new_msgs = list(msgs)
    orig = new_msgs[last_user_idx]
    if isinstance(orig.get("content"), str):
        new_msgs[last_user_idx] = {
            **orig,
            "content": f"{ctx}\n\n[USER REQUEST]\n{orig['content']}",
        }
    out = dict(payload)
    out["messages"] = new_msgs
    return out


class AkashicProxyHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    upstream = UPSTREAM
    top_k = 4

    def log_message(self, fmt: str, *args) -> None:
        print(f"[akashic-proxy] {fmt % args}", flush=True)

    def _forward(self, method: str) -> None:
        clen = int(self.headers.get("Content-Length", "0") or 0)
        body = self.rfile.read(clen) if clen > 0 else None

        is_chat = self.path.split("?")[0].endswith("/chat/completions")
        is_stream = False
        if is_chat and body:
            try:
                payload = json.loads(body.decode("utf-8"))
                is_stream = bool(payload.get("stream", False))
                payload = inject_context(payload, self.top_k)
                body = json.dumps(payload).encode("utf-8")
            except Exception as exc:
                self.log_message("inject skipped: %s", exc)

        target_url = f"{self.upstream}{self.path}"
        fwd_headers = {"Content-Type": self.headers.get("Content-Type", "application/json")}
        if "Authorization" in self.headers:
            fwd_headers["Authorization"] = self.headers["Authorization"]

        req = urllib.request.Request(target_url, data=body, headers=fwd_headers, method=method)
        try:
            with urllib.request.urlopen(req, timeout=300) as resp:
                self.send_response(resp.status)
                for k, v in resp.headers.items():
                    kl = k.lower()
                    if kl in ("transfer-encoding", "connection", "content-length"):
                        continue
                    self.send_header(k, v)
                if is_stream:
                    self.send_header("Cache-Control", "no-cache")
                    self.send_header("Connection", "close")
                    self.end_headers()
                    while True:
                        chunk = resp.readline()
                        if not chunk:
                            break
                        self.wfile.write(chunk)
                        self.wfile.flush()
                else:
                    data = resp.read()
                    self.send_header("Content-Length", str(len(data)))
                    self.send_header("Connection", "close")
                    self.end_headers()
                    self.wfile.write(data)
        except urllib.error.HTTPError as e:
            err_body = e.read()
            self.send_response(e.code)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(err_body)))
            self.send_header("Connection", "close")
            self.end_headers()
            self.wfile.write(err_body)
        except Exception as exc:
            err_body = json.dumps({"error": {"message": str(exc)}}).encode("utf-8")
            self.send_response(502)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(err_body)))
            self.send_header("Connection", "close")
            self.end_headers()
            self.wfile.write(err_body)

    def do_GET(self) -> None:
        self._forward("GET")

    def do_POST(self) -> None:
        self._forward("POST")

    def do_OPTIONS(self) -> None:
        self.send_response(204)
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Access-Control-Allow-Methods", "GET, POST, OPTIONS")
        self.send_header("Access-Control-Allow-Headers", "*")
        self.send_header("Content-Length", "0")
        self.send_header("Connection", "close")
        self.end_headers()


def exit_with_parent() -> None:
    """Exit when the IDE that spawned us dies (we get re-parented)."""
    import os, threading, time
    parent = os.getppid()

    def watch() -> None:
        while os.getppid() == parent:
            time.sleep(2)
        os._exit(0)

    threading.Thread(target=watch, daemon=True).start()


def main() -> None:
    global AKASHIC_BIN, PACKS_DIR
    ap = argparse.ArgumentParser(description="OpenAI proxy wiring Mojo Akashic into llama-server")
    ap.add_argument("--host", default="127.0.0.1")
    ap.add_argument("--port", type=int, default=8891)
    ap.add_argument("--upstream", default="http://127.0.0.1:8890")
    ap.add_argument("--top-k", type=int, default=4)
    ap.add_argument("--dkb", default=AKASHIC_BIN)
    ap.add_argument("--packs", default=PACKS_DIR)
    ap.add_argument("--exit-with-parent", action="store_true")
    args = ap.parse_args()
    if args.exit_with_parent:
        exit_with_parent()

    AKASHIC_BIN, PACKS_DIR = args.dkb, args.packs

    AkashicProxyHandler.upstream = args.upstream.rstrip("/")
    AkashicProxyHandler.top_k = args.top_k
    srv = ThreadingHTTPServer((args.host, args.port), AkashicProxyHandler)
    print(
        f"Akashic OpenAI Proxy listening on http://{args.host}:{args.port}/v1 -> {AkashicProxyHandler.upstream} (top_k={args.top_k}, 0% GPU lookup)",
        flush=True,
    )
    srv.serve_forever()


if __name__ == "__main__":
    main()
