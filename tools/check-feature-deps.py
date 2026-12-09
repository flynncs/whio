#!/usr/bin/env python3
"""fail if a feature crate depends on a feature it shouldn't.

each feature is its own crate, marked with a `# feature: x` line in its
Cargo.toml. a feature crate may only depend on the features listed for it in
ALLOWED (plus platform, db, llm, oidc and the like). cargo already stops
cycles and stops features from reaching into the apps; this keeps the layers
from quietly growing new edges.

when this fails: either the dependency is a mistake (move the code, or add a
trait the other side implements), or the layering really changed and
ALLOWED needs a line.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CRATES = ROOT / "crates"

# what each feature may use. lower layers first.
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

FEATURE = re.compile(r"(?m)^# feature: (\w+)$")


def main() -> int:
    manifests = {m: m.read_text() for m in sorted(CRATES.glob("*/Cargo.toml"))}
    # whio-x package name -> the feature it holds
    features = {
        "whio-" + m.parent.name: f.group(1)
        for m, text in manifests.items()
        if (f := FEATURE.search(text))
    }
    problems = []
    for feature in sorted(set(ALLOWED) - set(features.values())):
        problems.append(f"{feature}: listed in ALLOWED but no crate has `# feature: {feature}`")
    for manifest, text in manifests.items():
        m = FEATURE.search(text)
        if not m:
            continue
        feature = m.group(1)
        rel = manifest.relative_to(ROOT)
        if feature not in ALLOWED:
            problems.append(f"{rel}: {feature} is not listed in ALLOWED in {Path(__file__).name}")
            continue
        deps = text.split("[dev-dependencies]")[0]
        for dep in re.findall(r"(?m)^(whio-[a-z0-9-]+)", deps):
            other = features.get(dep)
            if other and other not in ALLOWED[feature]:
                problems.append(f"{rel}: {feature} must not use {other}")
    for p in problems:
        print(p)
    if problems:
        print(f"\n{len(problems)} feature dependency problem(s)")
        return 1
    print("feature dependencies ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
