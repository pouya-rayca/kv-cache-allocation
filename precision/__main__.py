"""Quantify the impact of calibrating precision on one part of a prefix."""

import argparse
import json

from .study import study


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name, value in (
        ("tokens", 4096),
        ("width", 32),
        ("page-size", 128),
        ("queries", 32),
        ("seeds", 12),
        ("seed", 10),
    ):
        parser.add_argument("--" + name, type=int, default=value)
    args = parser.parse_args()
    try:
        report = study(**vars(args))
    except ValueError as exc:
        parser.error(str(exc))
    print(json.dumps(report, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
