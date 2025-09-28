# Can a KV precision schedule generalize to another part of the prefix?

Consider a 4,096-token prefix. Calibration queries retrieve early positions and the allocator has enough bytes for uniform four-bit keys and values. If it spends more bytes preserving early pages, what happens when the next query retrieves a late position?

This optional CPU study complements the [page scheduler](../README.md). It measures attention error and the actual lengths of independently encoded pages. It leaves the Rust simulator and its physical page size unchanged.

## Reproduce the result

Run from the repository root with Python 3.11 or later.

```sh
python -m pip install -r precision/requirements.txt
OPENBLAS_NUM_THREADS=1 python -m precision > measured.json
python -m pytest -q precision/tests
```

[Recorded results](results.json) include all seeds, assigned bit widths, measured byte counts and paired intervals. The main comparison uses one attention head, 32 channels, 128 tokens per page and 32 queries for each of calibration, matched evaluation and shifted evaluation. Override defaults with `--tokens`, `--width`, `--page-size`, `--queries`, `--seeds` and `--seed`.

| Held-out retrieval | Uniform 4-bit NRMSE | Mixed NRMSE | Mean paired difference | 95% bootstrap interval |
| --- | ---: | ---: | ---: | ---: |
| First quarter | 0.126 | 0.169 | +0.043 | −0.007 to +0.105 |
| Remaining three quarters | 0.126 | 0.602 | +0.476 | +0.450 to +0.500 |

Positive changes indicate more error. On the matched workload, the mixed policy improved five of twelve seeds. The interval includes zero. Under the shift it improved none. Even perfect optimization of a calibration criterion can fail to preserve an unseen attention pattern. A deployment decision would require workload traces and model-level quality checks.

## Where the bytes go

The [codec](codec.py) stores a 12-byte little-endian header with row count, width, independent K and V bit widths and two reserved zero bytes. For a page of T rows and D channels, each low-bit key matrix uses ceil(TD × bits / 8) bytes plus 4D bytes for float32 channel scales. Values use one scale per token, costing 4T extra bytes. The two payloads round up independently. A final short page carries only its actual rows.

Each scale maps the maximum absolute value to the largest positive signed code. Ties round to even. A zero group gets scale one. Codes are shifted to nonnegative integers and packed into consecutive low-to-high lanes. The all-ones lane is reserved. Decoding validates scales, exact length, reserved bytes and unused tail bits. The optional 16-bit format stores raw IEEE half values without scales.

The default uniform budget is 151,936 bytes including headers and scales. This excludes allocator padding, process buffers, model weights and page tables. The precision experiment therefore counts a different quantity from device memory reserved by the scheduler.

## An additive proxy with an exhaustive check

```mermaid
flowchart TD
    P[Cache prefix] --> C[Independent per-page codecs]
    Q[Calibration queries] --> M[Prefix and suffix attention summaries]
    C --> L[Replace one page at a time]
    M --> L
    L --> F[Prune dominated cost and error states]
    F --> S[Freeze one feasible schedule]
    S --> T[Matched and shifted queries]
    L --> O[Small joint enumeration]
```

[Streaming attention](attention.py) retains a log partition and a normalized output for each query. To combine summaries with log masses a and b, compute z = logaddexp(a,b) and weight each output by exp(a−z) or exp(b−z). This avoids exponentiating unshifted logits. A prefix scan and reverse suffix scan recover each block's complement without subtracting nearly equal masses.

For each page and each pair of widths in {2,4,8}, reconstruct that page alone. The cost is its encoded length. The penalty is mean squared error against the full-precision output when every other page remains exact. The [allocator](allocation.py) minimizes the sum of those penalties under the uniform byte cap. It discards states that cannot pay for all remaining pages. Within one layer, a state using at least as many bytes with no lower penalty can be discarded because both states have identical future options. This gives an exact frontier for the additive objective. The frontier can grow substantially with the number of distinct byte costs.

Changing multiple pages also changes the softmax denominator. The exact joint output error need not equal the sum of isolated errors. For the tiny three-page experiment, enumerate all 729 mode combinations and compare the 235 affordable schedules. The default seed selects the same schedule under both objectives. The [regression test](tests/test_precision.py) retains seed 22 as a counterexample. There the selected MSE is 0.001129 while the best joint MSE is 0.000900. The two cases use a separate 24-token synthetic cache.

## Statistical interpretation

The [workload generator](study.py) draws Gaussian keys and values, doubles one key channel and scales every seventeenth value row. Each query is a perturbed copy of a sampled key. Calibration and matched queries independently sample with replacement from the first quarter of the same prefix. They may share retrieval positions. Shifted queries sample only the remaining positions. Every query can see the full prefix, as in single-step decoding.

Each trial uses the same queries and prefix for both policies. Normalize the root mean squared output error by the root mean square of the corresponding float64 reference. For the tail statistic, divide each query's RMSE by the same regime-wide reference scale before taking the 95th percentile. The report averages those percentiles over seeds. Percentile intervals use 4,000 paired bootstrap resamples of twelve independent cache seeds. The small number of seeds and the synthetic shift limit extrapolation.

The reference implementation favors inspection over throughput. It materializes the dense reference logits during evaluation and keeps per-block calibration summaries. It measures neither runtime acceleration, perplexity, accuracy on downstream tasks nor GPU bandwidth.
