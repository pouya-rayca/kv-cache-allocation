"""Reconstruct resource usage from completed intervals, independently of Rust."""

import argparse
import csv
import io
import math
import subprocess
from collections import Counter, defaultdict
from pathlib import Path


def check_trace(trace, details, summary):
    width = int(summary["width"])
    capacity = int(summary["pages"])
    private = summary["policy"] == "private"
    inputs = {r["id"]: r for r in trace}
    observed = {r["id"]: r for r in details}
    if (
        inputs.keys() != observed.keys()
        or len(inputs) != len(trace)
        or len(observed) != len(details)
    ):
        raise ValueError("request IDs are missing or duplicated")
    events = defaultdict(list)
    prefills = outputs = 0
    ttft = []
    for key, r in inputs.items():
        result = observed[key]
        start = result["admitted"]
        finish = result["finished"]
        if not r["arrival"] <= start < result["first"] <= finish:
            raise ValueError("event clocks are inconsistent")
        if finish - result["first"] + 1 < r["output"]:
            raise ValueError("decoder exceeded one token per tick")
        ttft.append(result["first"] - r["arrival"])
        eligible = 0 if private else r["shared"] // width
        if not 0 <= result["hit_pages"] <= eligible:
            raise ValueError("invalid prefix hit")
        prefills += r["prompt"] - result["hit_pages"] * width
        outputs += r["output"]
        total = (r["prompt"] + r["output"] + width - 1) // width
        # The requesting ID is part of every private page's identity.
        keys = [("shared", r["family"], i) for i in range(eligible)]
        keys.extend(("private", key, i) for i in range(total - eligible))
        events[start].append((1, keys))
        events[finish].append((-1, keys))

    prior = 0
    busy = area = saved = 0
    refs = Counter()
    for clock, actions in sorted(events.items()):
        span = clock - prior
        if refs:
            busy += span
            area += len(refs) * span
            saved += (sum(refs.values()) - len(refs)) * span
        # Endpoints at one clock are simultaneous. Retire before admitting.
        for change, keys in sorted(actions):
            for key in keys:
                refs[key] += change
                if refs[key] < 0:
                    raise ValueError("released an unheld page")
                if refs[key] == 0:
                    del refs[key]
        if len(refs) > capacity:
            raise ValueError("physical page budget exceeded")
        prior = clock
    if refs:
        raise ValueError("unreleased resources")
    expected = {
        "decode_tokens": outputs,
        "prefill_tokens": prefills,
        "ttft_p95": sorted(ttft)[math.ceil(0.95 * len(ttft)) - 1],
        "busy_ticks": busy,
        "mean_pinned": area / busy,
        "mean_pages_saved": saved / busy,
    }
    for field, value in expected.items():
        if abs(value - float(summary[field])) > 1e-6:
            raise ValueError(f"{field} expected {value}, received {summary[field]}")


def numeric(text):
    return [
        {key: int(value) for key, value in row.items()}
        for row in csv.DictReader(io.StringIO(text))
    ]


def validate(engine: Path):
    def invoke(*args, body=""):
        return subprocess.run(
            [str(engine.resolve()), *args],
            input=body,
            text=True,
            capture_output=True,
            check=True,
            timeout=30,
        ).stdout

    checked = 0
    for seed, regime in enumerate(["stationary", "shift", "unique"]):
        source = invoke(
            "generate", "--count", "64", "--regime", regime, "--seed", str(seed)
        )
        for policy in ["private", "lru", "frequency"]:
            for scheduler in ["fifo", "fit", "affinity"]:
                flags = [
                    "run",
                    "--verify",
                    "--pages",
                    "40",
                    "--policy",
                    policy,
                    "--scheduler",
                    scheduler,
                ]
                summary = next(csv.DictReader(io.StringIO(invoke(*flags, body=source))))
                details = numeric(invoke(*flags, "--details", body=source))
                check_trace(numeric(source), details, summary)
                checked += 1
    print(f"Validated {checked} independent reconstructions")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("engine", type=Path)
    validate(parser.parse_args().engine)
