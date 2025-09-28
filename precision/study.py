"""Controlled prefix-retrieval experiment with paired workload seeds."""

import itertools
from collections import Counter

import numpy as np

from .allocation import exact_comparison, frontier
from .attention import attend, calibrate, decode_attention, encode, partition
from .codec import Mode

MODES = tuple(Mode(a, b) for a, b in itertools.product([2, 4, 8], repeat=2))
BASE = Mode(4, 4)


def workload(seed, tokens, width, n_queries):
    """Use one fixed cache and three independently perturbed sets of queries."""
    if tokens < 8 or width < 4 or n_queries < 1:
        raise ValueError("need >=8 tokens, >=4 dimensions and >=1 query")
    rng = np.random.default_rng(seed)
    keys = rng.normal(size=(tokens, width))
    values = rng.normal(size=keys.shape)
    # Rare channel and row amplitude changes stress the two scaling axes.
    keys[:, 0] *= 2
    values[::17] *= 1.8
    split = tokens // 4

    def queries(start, stop):
        indices = rng.integers(start, stop, size=n_queries)
        return 2.0 * (keys[indices] + rng.normal(scale=0.5, size=(n_queries, width)))

    calibration = queries(0, split)
    holdout = {"matched": queries(0, split), "shifted": queries(split, tokens)}
    return keys, values, calibration, holdout


def errors(queries, reference, pages):
    approx = decode_attention(queries, pages)
    per_query = np.mean((reference - approx) ** 2, axis=1)
    scale = float(np.mean(reference**2))
    if scale == 0:
        raise ValueError("zero reference energy makes normalized error undefined")
    return {
        "nrmse": float(np.sqrt(per_query.mean() / scale)),
        "p95_normalized_rmse": float(np.quantile(np.sqrt(per_query / scale), 0.95)),
    }


def trial(seed, tokens, width, page_size, n_queries):
    keys, values, calibration, holdout = workload(seed, tokens, width, n_queries)
    blocks = partition(keys, values, page_size)
    fixed = encode(blocks, [BASE] * len(blocks))
    budget = sum(map(len, fixed))
    costs = calibrate(calibration, blocks, MODES)
    curve = frontier(costs, budget)
    chosen = curve[-1]
    mixed = encode(blocks, chosen.modes)
    usage = Counter(f"K{m.key}V{m.value}" for m in chosen.modes)
    metrics = {}
    for regime, q in holdout.items():
        ref = attend(q, keys, values).output
        metrics[regime] = {
            "uniform": errors(q, ref, fixed),
            "mixed": errors(q, ref, mixed),
        }
    return {
        "seed": seed,
        "uniform_bytes": budget,
        "mixed_bytes": sum(map(len, mixed)),
        "fp16_bytes": sum(len(Mode(16, 16).pack(*b)) for b in blocks),
        "frontier_size": len(curve),
        "allocation": dict(sorted(usage.items())),
        "metrics": metrics,
    }


def paired_summary(trials, seed, draws=4000):
    """Resample independent prefixes with policies and query regimes paired."""
    n = len(trials)
    if n < 2 or draws < 1:
        raise ValueError("need multiple prefixes and at least one bootstrap draw")
    sample = np.random.default_rng(seed).integers(n, size=(draws, n))
    result = {}
    for regime in ("matched", "shifted"):
        result[regime] = {}
        for metric in ("nrmse", "p95_normalized_rmse"):
            baseline, mixed = [
                np.array([t["metrics"][regime][policy][metric] for t in trials])
                for policy in ("uniform", "mixed")
            ]
            change = mixed - baseline
            interval = np.quantile(change[sample].mean(axis=1), [0.025, 0.975])
            result[regime][metric] = {
                "uniform": float(baseline.mean()),
                "mixed": float(mixed.mean()),
                "delta": float(change.mean()),
                "paired_interval": interval.tolist(),
                "seeds_improved": int(np.count_nonzero(change < 0)),
            }
    return result


def tiny_oracle(seed):
    k, v, q, _ = workload(seed, 24, 8, 6)
    blocks = partition(k, v, 8)
    menu = calibrate(q, blocks, MODES)
    budget = sum(len(BASE.pack(*b)) for b in blocks)
    return exact_comparison(q, blocks, menu, budget)


def study(tokens=4096, width=32, page_size=128, queries=32, seeds=12, seed=10):
    if seeds < 2 or seed < 0:
        raise ValueError("require >=2 seeds and a nonnegative initial seed")
    runs = [
        trial(s, tokens, width, page_size, queries) for s in range(seed, seed + seeds)
    ]
    return {
        "configuration": {
            "tokens": tokens,
            "width": width,
            "page_size": page_size,
            "queries_per_regime": queries,
            "seeds": seeds,
            "seed": seed,
        },
        "summary": paired_summary(runs, seed + seeds),
        "oracle": tiny_oracle(seed),
        "trials": runs,
    }
