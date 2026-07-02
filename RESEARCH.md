# Can faster admission require more prefill work?

[Raw sweep](examples/sweep.csv) · [Scheduler](src/schedule.rs) · [Trace contract](docs/trace.md) · [Allocator invariants](docs/allocator.md)

## Hold the cache policy fixed

The main [paired report](examples/comparison.md) compares every configuration with private FIFO. That baseline changes two things when comparing a prefix cache with a different admission rule. Here we retain the LRU cache in every run and change admission only.

For each regime and seed, subtract LRU FIFO from LRU fit or LRU affinity. The first-token statistic is computed within a 240-request trace. Average the four paired differences, giving every trace the same weight.

| Traffic | Admission | Mean change in p95 ticks | Range across seeds | Mean change in prefill tokens |
|---|---|---:|---:|---:|
| Stable | Fit | −2.25 | −6 to 2 | +72 |
| Stable | Affinity | −1.50 | −4 to 1 | −20 |
| Shift | Fit | −2.00 | −6 to 2 | +32 |
| Shift | Affinity | −1.75 | −4 to 1 | −48 |
| Unique | Fit | −2.75 | −11 to 5 | 0 |
| Unique | Affinity | −2.75 | −11 to 5 | 0 |

## Recalculate from the sweep

Run from the root using the Python standard library. The recorded design fixes the pool at 72 pages and the page width at 16 tokens. Include these settings in the join key if you extend the sweep.

```sh
python - <<'PYTHON'
import csv
from statistics import mean

with open("examples/sweep.csv") as f:
    rows = list(csv.DictReader(f))
for regime in sorted({r["regime"] for r in rows}):
    by_key = {(r["seed"], r["scheduler"]): r for r in rows
              if r["regime"] == regime and r["policy"] == "lru"}
    for rule in ("fit", "affinity"):
        pairs = [(by_key[s, "fifo"], by_key[s, rule])
                 for s in sorted({s for s, _ in by_key})]
        assert len(pairs) == 4
        def contrasts(name):
            return [int(b[name]) - int(a[name]) for a, b in pairs]
        delta = contrasts("ttft_p95")
        print(regime, rule, mean(delta), min(delta), max(delta),
              mean(contrasts("prefill_tokens")))
PYTHON
```

## Read one pair by hand

Stationary seed 42 provides a counterexample to the average result. With LRU FIFO the 95th percentile is 44 ticks. Under fit admission it rises to 46. Prefill rises from 11,822 to 11,966 tokens. The hit count falls from 713 to 704 pages, a nine-page difference. Nine pages × 16 tokens explains the extra 144 prefill tokens.

With unique prefixes there are no shared pages to recover. Prefill work stays constant while queue order can still change time to first token. This control separates an admission effect from avoided computation.

## Limits of the comparison

All reported ranges include zero. Four workloads cannot establish a dependable latency improvement across new arrival patterns. The average of per-trace p95 differences also differs from the difference between percentiles of pooled requests. For an operational decision, collect request-level measurements on the target hardware and retain queue age, prompt length and completion status.

## Related experiment

[Mixed-precision allocation and retrieval shift](precision/README.md)

The [precision study](precision/results.json) packs actual key and value pages, then measures attention error when query locations shift. A tiny exhaustive search shows where adding single-page errors can choose the wrong schedule. These measurements cover encoded bytes and numerical error on synthetic tensors.
