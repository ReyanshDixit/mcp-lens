#!/usr/bin/env python3
"""Convert one or more load-test JSON results to the requested CSV schema."""
import argparse
import csv
import json
from pathlib import Path
import sys

FIELDS = [
    "timestamp", "concurrent_sessions", "concurrent_calls", "p50_ms",
    "p95_ms", "p99_ms", "errors", "rss_mb", "db_size_mb",
]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("results", type=Path, nargs="+")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    records = [json.loads(path.read_text()) for path in args.results]
    rows = [{key: record[key] for key in FIELDS} for record in records]
    if args.output:
        with args.output.open("w", newline="") as handle:
            writer = csv.DictWriter(handle, fieldnames=FIELDS)
            writer.writeheader()
            writer.writerows(rows)
    else:
        writer = csv.DictWriter(sys.stdout, fieldnames=FIELDS)
        writer.writeheader()
        writer.writerows(rows)


if __name__ == "__main__":
    main()
