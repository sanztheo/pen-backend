#!/usr/bin/env python3
"""Convert cargo JSON diagnostics into GitHub Actions error annotations.

Deduplicates by (error-code, location) so one run surfaces as many DISTINCT
root causes as possible. Logs are not downloadable in every environment —
annotations are the error channel.
"""
import json
import sys


def emit(kind: str, text: str, limit: int = 30000) -> None:
    text = text.replace("%", "%25").replace("\r", "").replace("\n", "%0A")
    if len(text) > limit:
        text = text[:limit] + "%0A…[truncated]"
    print(f"::{kind}::{text}")


def key_of(rendered: str) -> str:
    # First two lines carry the error code and the location.
    lines = rendered.strip().splitlines()[:2]
    return "\n".join(lines)


def main() -> int:
    json_path, err_path, status = sys.argv[1], sys.argv[2], int(sys.argv[3])
    seen: dict = {}
    order: list = []
    count = 0
    try:
        with open(json_path, "r", errors="replace") as fh:
            for line in fh:
                try:
                    msg = json.loads(line)
                except json.JSONDecodeError:
                    continue
                if msg.get("reason") != "compiler-message":
                    continue
                m = msg.get("message", {})
                if m.get("level") != "error":
                    continue
                rendered = m.get("rendered") or m.get("message", "")
                count += 1
                k = key_of(rendered)
                if k not in seen:
                    seen[k] = rendered
                    order.append(k)
    except FileNotFoundError:
        pass

    for k in order[:40]:
        emit("error", seen[k])

    if count == 0 and status != 0:
        # Non-rustc failure (manifest, network…): surface stderr tail.
        try:
            with open(err_path, "r", errors="replace") as fh:
                tail = fh.readlines()[-120:]
            emit("error", "".join(tail) or f"command failed with status {status}")
        except FileNotFoundError:
            emit("error", f"command failed with status {status}")

    emit("notice", f"cargo diagnostics: {count} error(s), {len(seen)} unique, exit={status}")
    return status


if __name__ == "__main__":
    sys.exit(main())
