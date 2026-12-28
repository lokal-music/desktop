"""Automated design-token compliance auditor for Lokal GPUI UI sources.

Checks every `.rs` file in `native/crates/lokal-ui/src/` for off-scale literals:
  - Spacing (`.p/.px/.py/.pt/.pb/.pl/.pr/.gap/.gap_x/.gap_y/.m/.mx/.my/.mt/.mb/.ml/.mr(px(N))`)
  - Typography (`.text_size(px(N))`)
  - Border radius (`.rounded*(px(N))`)

Exits 0 iff total violations == 0.
"""

from __future__ import annotations

import glob
import re
import sys
from pathlib import Path

ALLOWED_SPACING = {0.0, 2.0, 4.0, 8.0, 12.0, 16.0, 24.0, 32.0, 48.0, 104.0, 112.0, 120.0, 144.0}
ALLOWED_TEXT = {11.0, 12.0, 13.0, 15.0, 18.0, 20.0, 24.0, 32.0, 34.0}
ALLOWED_RADII = {0.0, 4.0, 8.0, 12.0, 16.0, 999.0}

RE_SPACING = re.compile(
    r"\.(?:p|px|py|pt|pb|pl|pr|gap|gap_x|gap_y|m|mx|my|mt|mb|ml|mr)\(px\((-?[0-9]+(?:\.[0-9]+)?)\)\)"
)
RE_TEXT = re.compile(r"\.text_size\(px\(([0-9]+(?:\.[0-9]+)?)\)\)")
RE_RADII = re.compile(r"\.rounded(?:_[a-z]+)?\(px\(([0-9]+(?:\.[0-9]+)?)\)\)")


def main() -> int:
    src_glob = str(Path(__file__).resolve().parent.parent / "crates" / "lokal-ui" / "src" / "*.rs")
    spacing_v = []
    text_v = []
    radii_v = []

    for path_str in sorted(glob.glob(src_glob)):
        name = Path(path_str).name
        if name == "design_tokens.rs":
            continue
        lines = Path(path_str).read_text(encoding="utf-8", errors="ignore").splitlines()
        for ln_no, line in enumerate(lines, 1):
            for m in RE_SPACING.finditer(line):
                val = float(m.group(1))
                # Allow negative overlapping margins on strict 4px grid
                if abs(val) not in ALLOWED_SPACING:
                    spacing_v.append((name, ln_no, val, line.strip()))
            for m in RE_TEXT.finditer(line):
                val = float(m.group(1))
                if val not in ALLOWED_TEXT:
                    text_v.append((name, ln_no, val, line.strip()))
            for m in RE_RADII.finditer(line):
                val = float(m.group(1))
                if val not in ALLOWED_RADII:
                    radii_v.append((name, ln_no, val, line.strip()))

    print(f"Spacing violations:    {len(spacing_v)}")
    print(f"Typography violations: {len(text_v)}")
    print(f"Radius violations:     {len(radii_v)}")

    total = len(spacing_v) + len(text_v) + len(radii_v)
    if total > 0:
        for label, items in [("SPACING", spacing_v[:15]), ("TEXT", text_v[:15]), ("RADIUS", radii_v[:15])]:
            if items:
                print(f"\nSample {label} violations:")
                for name, ln_no, val, snippet in items:
                    print(f"  {name}:{ln_no} ({val})  {snippet[:90]}")
        return 1
    print("\nPASS: 0 design-token violations across lokal-ui!")
    return 0


if __name__ == "__main__":
    sys.exit(main())
