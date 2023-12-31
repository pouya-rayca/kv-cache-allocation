"""Compute paired per-trace changes without pooling individual requests."""

import argparse
import csv
import statistics
from collections import defaultdict
from pathlib import Path


def paired(rows):
    groups = defaultdict(dict)
    for row in rows:
        key = tuple(row[k] for k in ("regime", "pages", "width", "requests", "seed"))
        policy = (row["policy"], row["scheduler"])
        if policy in groups[key]:
            raise ValueError("repeated policy on one trace")
        groups[key][policy] = row
    expected = {
        (a, b)
        for a in ("private", "lru", "frequency")
        for b in ("fifo", "fit", "affinity")
    }
    if not groups or any(set(g) != expected for g in groups.values()):
        raise ValueError("expected the complete policy grid")
    observed = defaultdict(list)
    for key, grid in groups.items():
        reference = grid["private", "fifo"]
        for pair, row in grid.items():
            if row["decode_tokens"] != reference["decode_tokens"]:
                raise ValueError("output counts differ")
            delta = int(row["ttft_p95"]) - int(reference["ttft_p95"])
            gain = 1 - int(row["prefill_tokens"]) / int(reference["prefill_tokens"])
            observed[key[:-1] + pair].append((delta, gain))
    return observed


def render(observed):
    lines = [
        "# Paired simulation results",
        "",
        "Changes relative to private allocation with FIFO admission, averaged over workload seeds. Negative first-token deltas indicate earlier service. The range spans the observed per-seed deltas.",
        "",
        "| Regime | Pages × width | Requests | Policy | Admission | Seeds | Mean p95 delta | Range | Prefill saved |",
        "|---|---|---:|---|---|---:|---:|---:|---:|",
    ]
    for key, pairs in sorted(observed.items()):
        regime, pages, width, count, policy, scheduler = key
        changes, gains = zip(*pairs, strict=True)
        lines.append(
            f"| {regime} | {pages} × {width} | {count} | {policy} | {scheduler} | {len(changes)} | {statistics.mean(changes):.2f} | {min(changes)} to {max(changes)} | {statistics.mean(gains):.1%} |"
        )
    return "\n".join(lines)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sweep", type=Path)
    with parser.parse_args().sweep.open() as stream:
        print(render(paired(csv.DictReader(stream))))
