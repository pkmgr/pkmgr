#!/usr/bin/env python3
"""Normalize generated and committed license text before drift comparison."""

from pathlib import Path
import sys


def normalize(path: Path) -> None:
    lines = path.read_text(encoding="utf-8").splitlines()
    while lines and not lines[-1].strip():
        lines.pop()
    path.write_text("\n".join(line.rstrip() for line in lines) + "\n", encoding="utf-8")


if __name__ == "__main__":
    for filename in sys.argv[1:]:
        normalize(Path(filename))
