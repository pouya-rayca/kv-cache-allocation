# A paired experiment on prefix locality

The reference sweep generates 240 requests per trace for seeds 42 through 45. Each seed produces the same arrival times, prompt lengths and decode lengths across all three regimes. Only family membership changes. Trace arrivals cluster in bursts of twelve with a longer gap before the next burst. Prompts share up to 64 tokens and add 1–64 private tokens. Most outputs have 8–39 tokens. A longer tail has 72–111.

* Stationary traffic directs approximately 76% of requests to three common templates.
* Shifted traffic rotates template identifiers halfway through the trace.
* Unique traffic gives each request its own family.

Every trace is replayed with private allocation, LRU and frequency-based eviction, crossed with FIFO, first-fit and affinity admission. With four seeds this produces 108 summary rows. Each summary contains a distinct trace-policy observation. The paired comparison first subtracts the matching private FIFO p95 from each policy p95, then averages across seeds. The reported range covers observed per-seed deltas. It is not a confidence interval.

## Validate the comparison

```sh
bin/kvsim sweep --verify > runs/repeated.csv
diff -u examples/sweep.csv runs/repeated.csv
python analysis/compare.py runs/repeated.csv
```

The independent replay derives physical page identities from input lengths and the sharing contract. It sweeps half-open service intervals and accumulates the number of distinct active pages and extra references. It checks request ordering, work conservation, busy ticks and summary percentiles. It does not independently replay candidate ranking or replacement order.

## Stress tests

Try `--starvation 0` to force every scheduler to inspect only the queue head. Hold memory fixed and change `--chunk` to study competition between prefill and decode. Use a smaller page pool to expose eviction pressure, ensuring that the longest request still fits.

The synthetic costs use linear prefill work and a constant decode charge, independent of attention length. The scheduling effects are meaningful only within those assumptions. Calibrating this model to real service would require measured kernel costs, distributions of unpredictable decode lengths and an explicit policy for growing or preempting reservations.
