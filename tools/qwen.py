#!/usr/bin/env python3
"""Delegate a coding task to the local Qwen model (OpenAI-compatible endpoint).

Usage:
    qwen.py TASK.md --out STAGING_DIR [--ctx FILE ...] [--think] [--max-tokens N]

The model must answer with one or more blocks of the form

    === FILE: relative/path.rs ===
    ...file contents...
    === END FILE ===

Files are written under STAGING_DIR for review; nothing touches the source tree
directly. The raw streamed answer is kept in STAGING_DIR/_raw.md.
"""
import argparse
import json
import os
import re
import sys
import time
import urllib.request

ENDPOINT = os.environ.get("QWEN_ENDPOINT", "http://localhost:8888/v1/chat/completions")
MODEL = os.environ.get("QWEN_MODEL", "unsloth/Qwen4-35B-A3B-GGUF")
KEY_FILE = os.path.expanduser("~/.unsloth_api_key")

SYSTEM = """You are a meticulous Rust engineer on a team building "Pocket System", a scientifically
accurate 3D solar-system sandbox using Bevy 0.20.1 and bevy_egui 0.43.
A senior engineer gives you precise specifications; follow them exactly. Rules:
- Rust edition 2024. Idiomatic, documented code (/// doc comments on public items).
- Never invent physical constants: use only the numbers given in the spec.
- f64 for all astronomy math. No `unwrap()` on fallible runtime data; panics only for programmer errors.
- Include unit tests (#[cfg(test)]) when the spec asks for them.
- Do not add dependencies beyond those listed in the spec.
- Output ONLY file blocks, each exactly:
=== FILE: path/relative/to/repo ===
<complete file contents>
=== END FILE ===
No commentary outside the blocks. Never abbreviate code with "..." or "rest unchanged"."""


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("task")
    ap.add_argument("--out", required=True)
    ap.add_argument("--ctx", nargs="*", default=[])
    ap.add_argument("--think", action="store_true")
    ap.add_argument("--max-tokens", type=int, default=32000)
    args = ap.parse_args()

    with open(args.task, encoding="utf-8") as f:
        task = f.read()
    ctx_parts = []
    for path in args.ctx:
        with open(path, encoding="utf-8") as f:
            ctx_parts.append(f"--- CONTEXT FILE: {path} ---\n{f.read()}\n--- END CONTEXT FILE ---")
    user = ("\n\n".join(ctx_parts) + "\n\n" if ctx_parts else "") + "TASK:\n" + task

    with open(KEY_FILE, encoding="utf-8") as f:
        key = f.read().strip()
    body = {
        "model": MODEL,
        "messages": [{"role": "system", "content": SYSTEM}, {"role": "user", "content": user}],
        "max_tokens": args.max_tokens,
        "temperature": 0.3,
        "stream": True,
        "chat_template_kwargs": {"enable_thinking": bool(args.think)},
    }
    req = urllib.request.Request(
        ENDPOINT,
        data=json.dumps(body).encode(),
        headers={"Authorization": f"Bearer {key}", "Content-Type": "application/json"},
    )
    os.makedirs(args.out, exist_ok=True)
    raw_path = os.path.join(args.out, "_raw.md")
    t0 = time.time()
    n = 0
    content = []
    with urllib.request.urlopen(req, timeout=7200) as resp, open(raw_path, "w", encoding="utf-8") as raw:
        for line in resp:
            line = line.decode("utf-8", "replace").strip()
            if not line.startswith("data:"):
                continue
            data = line[5:].strip()
            if data == "[DONE]":
                break
            try:
                delta = json.loads(data)["choices"][0]["delta"]
            except (KeyError, IndexError, json.JSONDecodeError):
                continue
            piece = delta.get("content") or ""
            if piece:
                content.append(piece)
                raw.write(piece)
                raw.flush()
                n += 1
    text = "".join(content)
    blocks = re.findall(r"=== FILE: (.+?) ===\n(.*?)\n=== END FILE ===", text, flags=re.S)
    for rel, body_txt in blocks:
        rel = rel.strip().lstrip("/")
        if ".." in rel.split("/"):
            print(f"skipping suspicious path {rel}", file=sys.stderr)
            continue
        dest = os.path.join(args.out, rel)
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        with open(dest, "w", encoding="utf-8") as f:
            f.write(body_txt.rstrip() + "\n")
    dt = time.time() - t0
    print(f"{len(blocks)} file(s), {n} chunks, {dt:.0f}s -> {args.out}")
    for rel, _ in blocks:
        print("  ", rel.strip())
    return 0 if blocks else 1


if __name__ == "__main__":
    sys.exit(main())
