# Request and measurement contract

Use an optional header followed by six comma-separated unsigned integers per request. Blank lines and embedded delimiters are invalid.

```csv
id,arrival,family,shared,prompt,output
0,0,1,16,20,8
1,0,1,16,20,8
```

| Field | Meaning |
| --- | --- |
| id | Unique request identifier and tie breaker |
| arrival | Earliest admission tick |
| family | Canonical prefix history ID |
| shared | Number of initial tokens drawn from this family’s common sequence |
| prompt | Total prompt tokens, including the shared tokens |
| output | Exact number of tokens the simulated decoder must produce |

Use disjoint family IDs across unrelated templates, model revisions and isolation domains. The simulator accepts IDs on trust. It does not infer equivalence from strings or enforce a security boundary. Shared length must not exceed prompt length. Prompt and output must be positive.

## Walk through a collision

Run the [tiny trace](../examples/tiny.csv) with four physical pages. Request 0 needs two pages, one shared and one private. Request 1 initially sees the same prefix under construction. Request 0 publishes after processing 20 cold tokens at tick zero. At tick one request 1 acquires the shared page. Its four remaining prompt tokens fit in one prefill visit. Request 1 finishes at tick ten. Request 4 arrives at tick sixteen and issues its first token at seventeen using the resident prefix.

## Read the output

The `--details` mode sorts rows by request ID. Times use half-open service intervals from admission through completion. A token computed during tick t is available at t + 1. Waiting time is admission minus arrival. TTFT is first token time minus arrival. End-to-end latency is completion minus arrival.

Without `--details`, the simulator writes one summary row. Nearest-rank percentiles use ascending order and the ceiling of the requested fraction times the sample count.

| Metric | Interpretation |
| --- | --- |
| decode_per_tick | Total output tokens divided by final completion minus first arrival, including idle gaps |
| hit_rate | Ready page acquisitions divided by potentially reusable full pages. Zero for an empty denominator |
| pressure_checks and flight_checks | Failed queue-head previews, including repeated checks within a tick |
| backfills | Admissions that bypass an earlier queued request |
| peak_resident | Largest physical occupancy including evictable pages |
| mean_pinned | Average number of distinct physical reservations over busy ticks |
| mean_pages_saved | Average number of additional references to already pinned pages |
| mean_slack_tokens | Average total terminal-page alignment waste across active reservations |

Bounds include 100,000 input rows, 50 million aggregate prompt and output tokens and one million physical pages. Large traces with adversarial queue behavior may take substantial CPU time inside these bounds.
