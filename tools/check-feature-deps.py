#!/usr/bin/env python3
"""Fail if a domain module inside crates/whio depends on a module it shouldn't."""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WHIO_SRC = ROOT / "crates" / "whio" / "src"

ALLOWED: dict[str, set[str]] = {
    "auth": set(),
    "library": {"auth"},
    "metadata": {"library"},
    "queue": {"library", "auth"},
    "listens": {"library", "auth"},
    "acquisition": {"library", "auth"},
    "playlists": {"library", "auth", "listens"},
    "discovery": {"library", "auth", "listens", "metadata"},
    "playback": {"library", "auth", "listens", "queue"},
}

IMPORT_RE = re.compile(r"\bcrate::(" + "|".join(ALLOWED) + r")::")


def main() -> int:
    problems = []
    for mod, allowed in ALLOWED.items():
        mod_dir = WHIO_SRC / mod
        mod_file = WHIO_SRC / f"{mod}.rs"
        if mod_dir.is_dir():
            files = sorted(mod_dir.rglob("*.rs"))
        elif mod_file.is_file():
            files = [mod_file]
        else:
            problems.append(f"missing domain module: {mod_dir.relative_to(ROOT)}")
            continue
        for rs in files:
            text = rs.read_text()
            for match in IMPORT_RE.finditer(text):
                other = match.group(1)
                if other != mod and other not in allowed:
                    rel = rs.relative_to(ROOT)
                    problems.append(f"{rel}: {mod} must not use {other}")
                    break
    for p in problems:
        print(p)
    if problems:
        print(f"\n{len(problems)} module dependency problem(s)")
        return 1
    print("module dependencies ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
