#!/usr/bin/env python3
"""fail if a feature reaches into something it shouldn't.

each folder under crates/core/src/features is a feature (none are left: they
all moved to their own crates). non-test code in a
feature may only name the features and integrations listed for it in
ALLOWED, and never `app`, `facades` or `jobs`. tests are left alone.

features already pulled out into their own crate (a `# feature: x` line in
their Cargo.toml) are checked by their whio-* dependencies instead.

when this fails: either the import is a mistake (move the code, or add a
trait the other side implements), or the layering really changed and
ALLOWED needs a line. new edges that make a cycle are always a mistake.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FEATURES = ROOT / "crates" / "core" / "src" / "features"

# what each feature may use besides `platform`. lower layers first.
ALLOWED: dict[str, set[str]] = {
    "auth": set(),
    "music_library": {"auth"},
    "metadata": {"music_library"},
    "queue": {"music_library", "auth"},
    "listens": {"music_library", "auth"},
    "acquisition": {"music_library", "auth"},
    "playlists": {"music_library", "auth", "listens"},
    "discovery": {"music_library", "auth", "listens", "metadata"},
    "playback": {"music_library", "auth", "listens", "queue"},
}

NEVER = {"app", "facades", "jobs"}

# single files allowed one extra edge, until they move out of the feature.
EXCEPTIONS: set[tuple[str, str]] = set()

USE = re.compile(r"(?ms)^\s*(?:pub(?:\([a-z]+\))?\s+)?use\s+([^;]*?);")
TOKEN = re.compile(r"::|[{},*]|\bas\b|[A-Za-z_][A-Za-z0-9_]*")
INLINE = re.compile(r"\bcrate::((?:features|integrations)::\w+|app|facades|jobs)\b")
CRATE_INLINE = re.compile(r"\bwhio_(\w+)::")
CRATES = ROOT / "crates"
# whio_x crate name -> the feature it holds
CRATE_FEATURE = {
    "whio_" + m.parent.name.replace("-", "_"): f.group(1)
    for m in CRATES.glob("*/Cargo.toml")
    if (f := re.search(r"(?m)^# feature: (\w+)$", m.read_text()))
}


def flatten(body: str) -> list[list[str]]:
    tokens = TOKEN.findall(body) + [";"]

    def parse(i: int) -> tuple[list[list[str]], int]:
        prefix: list[str] = []
        while True:
            t = tokens[i]
            if t == "{":
                i += 1
                out: list[list[str]] = []
                while tokens[i] != "}":
                    sub, i = parse(i)
                    out += [prefix + p for p in sub]
                    if tokens[i] == ",":
                        i += 1
                return out, i + 1
            if t == "*":
                return [prefix + ["*"]], i + 1
            prefix.append(t)
            i += 1
            if tokens[i] == "::":
                i += 1
                continue
            if tokens[i] == "as":
                i += 2
            return [prefix], i

    paths, _ = parse(0)
    return paths


def target(path: list[str]) -> str | None:
    if path and path[0] in CRATE_FEATURE:
        return CRATE_FEATURE[path[0]]
    if len(path) < 2 or path[0] != "crate":
        return None
    if path[1] in NEVER:
        return path[1]
    if path[1] in ("features", "integrations") and len(path) > 2:
        return path[1] + "::" + path[2] if path[1] == "integrations" else path[2]
    return None


def is_test(path: Path) -> bool:
    name = path.name
    return (
        name.startswith("test_")
        or name.endswith("_tests.rs")
        or name == "tests.rs"
        or "tests" in path.parts
    )


def strip_comments(source: str) -> str:
    source = re.sub(r"/\*.*?\*/", "", source, flags=re.S)
    return re.sub(r"//[^\n]*", "", source)


def strip_test_modules(source: str) -> str:
    """drop inline `#[cfg(test)] mod x { ... }` blocks."""
    out = []
    i = 0
    marker = re.compile(r"#\[cfg\((?:all\()?test[^\]]*\]\s*(?:pub(?:\([a-z]+\))?\s+)?mod\s+\w+\s*\{")
    while True:
        m = marker.search(source, i)
        if not m:
            out.append(source[i:])
            break
        out.append(source[i : m.start()])
        depth, j = 1, m.end()
        while depth and j < len(source):
            depth += {"{": 1, "}": -1}.get(source[j], 0)
            j += 1
        i = j
    return "".join(out)


def main() -> int:
    problems = []
    for feature_dir in sorted(p for p in FEATURES.glob("*") if p.is_dir()):
        feature = feature_dir.name
        allowed = ALLOWED.get(feature)
        if allowed is None:
            problems.append(f"{feature}: not listed in ALLOWED in {Path(__file__).name}")
            continue
        for file in sorted(feature_dir.rglob("*.rs")):
            if is_test(file):
                continue
            source = strip_test_modules(strip_comments(file.read_text()))
            local = file.relative_to(FEATURES).as_posix()
            names = set()
            for m in USE.finditer(source):
                for path in flatten(m.group(1)):
                    names.add(target(path))
            for m in INLINE.finditer(source):
                names.add(target(["crate", *m.group(1).split("::")]))
            for m in CRATE_INLINE.finditer(source):
                names.add(target(["whio_" + m.group(1)]))
            for name in sorted(n for n in names if n):
                if name == feature:
                    continue
                if (local, name) in EXCEPTIONS:
                    continue
                if name in NEVER or name not in allowed:
                    rel = file.relative_to(ROOT)
                    problems.append(f"{rel}: {feature} must not use {name}")
    for manifest in sorted(CRATES.glob("*/Cargo.toml")):
        text = manifest.read_text()
        m = re.search(r"(?m)^# feature: (\w+)$", text)
        if not m:
            continue
        feature = m.group(1)
        deps = text.split("[dev-dependencies]")[0]
        for dep in re.findall(r"(?m)^(whio-[a-z_-]+)", deps):
            name = CRATE_FEATURE.get(dep.replace("-", "_"))
            if name and name not in ALLOWED.get(feature, set()):
                rel = manifest.relative_to(ROOT)
                problems.append(f"{rel}: {feature} must not use {name}")
    for p in problems:
        print(p)
    if problems:
        print(f"\n{len(problems)} feature dependency problem(s)")
        return 1
    print("feature dependencies ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
