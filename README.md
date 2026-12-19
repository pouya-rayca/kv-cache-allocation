# Paged KV cache · a scheduler you can replay

A request arrives at tick 16. Its prompt is sixteen tokens long. It generates a token in that same tick, although the only previous reader of its prefix finished six ticks ago. **The page survived without a reader.** That distinction between a page that occupies space and a page a request still needs drives almost every result in this simulator.

[Run the trace](#first-run) · [Count pages](#a-conservation-law-for-pages) · [Compare policies](#two-experiments-hidden-in-one-sweep) · [Study numerical error](#what-changes-when-a-page-has-fewer-bits) · [Validate a change](#verification)

![Request 1 waits one tick for publication. Request 4 uses the idle prefix at tick 16 and decodes immediately.](figures/request-timeline.svg)

The bars show when each request consumes work in the [five-request fixture](examples/tiny.csv). Read their right edges as completion times. This is a discrete-time CPU simulation. One tick is an accounting interval with a configurable work budget. There is no conversion from these ticks to GPU milliseconds.

## First run

With Rust 1.75 or later, a system linker and Python 3.11 or later, the base experiment builds without a dependency download. Run from the repository root.

```sh
mkdir -p bin runs
rustc --edition 2021 -O src/main.rs -o bin/kvsim
bin/kvsim run --pages 4 --verify --details < examples/tiny.csv
```

The rows below are ordered by request ID. The first token produced during tick 1 becomes visible at time 2. That convention matters when measuring how long a request waited.

| ID | Arrival | Admitted | First token visible | Finished | Queue wait | Prefix page hits |
|---:|---:|---:|---:|---:|---:|---:|
| 0 | 0 | 0 | 2 | 9 | 0 | 0 |
| 1 | 0 | 1 | 3 | 10 | 1 | 1 |
| 2 | 1 | 1 | 3 | 5 | 0 | 0 |
| 3 | 4 | 5 | 7 | 10 | 1 | 0 |
| 4 | 16 | 16 | 17 | 21 | 0 | 1 |

### Read the first two admissions by hand

Requests 0 and 1 belong to family 1. Each needs a 20-token prompt followed by eight output tokens. Sixteen tokens fit on a page. Either request alone occupies two pages. Only the first full page can be shared.

At time zero the allocator reserves a prefix page and a private page for request 0. Request 1 finds a matching key under construction. Space is available, but the second request cannot read an unfinished prefix. The first request spends twenty units on prefill. Publication happens after that visit, so request 1 has to wait until the next admission phase.

```mermaid
sequenceDiagram
    participant Q as Arrival queue
    participant S as Scheduler
    participant P as Prefix page
    Q->>S: Tick 0 · requests 0 and 1
    S->>P: Reserve for request 0
    S->>P: Preview request 1
    P-->>S: Still building
    S->>P: Publish after prefill
    Q->>S: Tick 1 · request 2 also ready
    S->>P: Acquire for request 1
    P-->>S: Two readers
    S->>S: Reserve private page for request 2
```

Request 1 has just four cold tokens left. Request 2 needs a private page, taking occupancy to four pages. At tick 4 request 3 sees pressure. Request 2 finishes at time 5, freeing the page that lets request 3 start. These are two distinct reasons to wait. Adding pages can help request 3, while request 1 is waiting for publication.

Try the same command with `--pages 5`. Before running it, predict which admission time will move. To inspect totals, omit `--details` and compare the counters with the [trace contract](docs/trace.md).

## A conservation law for pages

For a prompt of length $P$, a known output length $D$, a shareable prefix of length $S$ and page width $B$, the logical reservation and the maximum number of shareable pages are

$$
L=\left\lceil(P+D)/B\right\rceil,\qquad H=\left\lfloor S/B\right\rfloor.
$$

Under a sharing policy, the private reservation is $L-H$. A partially shared boundary page stays private. At tick 1 the three active requests have five logical pages in total. The shared prefix has two references, so the pool needs only four physical pages. The saved page is the second reference to a single physical object.

```mermaid
flowchart TB
    A["Request 0"] --> P["Family 1 · depth 0"]
    B["Request 1"] --> P
    A --> Q["Private 0"]
    B --> R["Private 1"]
    C["Request 2"] --> U["Private 2"]
    subgraph Pool["Four physical pages at tick 1"]
        P
        Q
        R
        U
    end
```

At any instant, sum the logical page counts of all active requests. Subtract the number of distinct pinned physical pages. The remainder must equal the sum of references beyond the first on each shared page. Idle pages contribute nothing to either side. A mismatch suggests double reservation, a missing release or an incorrect count of distinct pages.

A cache hit is different from concurrent sharing. Request 4 reuses an idle page. It avoids sixteen tokens of work, yet never overlaps the prior readers. That is why the [reporter](src/report.rs) exposes both a hit rate and mean pages saved.

### Ownership before eviction

```mermaid
stateDiagram-v2
    [*] --> Building : cold admission
    Building --> Pinned : publish
    Pinned --> Pinned : acquire another reference
    Pinned --> Idle : release last reference
    Idle --> Pinned : reuse
    Idle --> [*] : evict
```

A preview in [cache.rs](src/cache.rs) must leave the pool unchanged. It identifies missing keys and private demand, calculates the number of victims needed and excludes both live pages and idle pages the candidate wants to reuse. If the remaining victims are insufficient, the preview fails. A successful commit evicts, reserves and updates references before another candidate is considered.

The implementation allows holes in the resident prefix. A key combines a family identifier and a page depth, and the identifier stands for the entire causal history. A deeper page can remain useful after an earlier one has been evicted. A runtime requiring a contiguous prefix would need a different lookup rule. The [allocator notes](docs/allocator.md) give the algorithm and worst-case search cost.

## Two experiments hidden in one sweep

```sh
bin/kvsim generate --regime shift --count 240 --seed 42 > runs/trace.csv
bin/kvsim run --policy lru --scheduler affinity --verify < runs/trace.csv
bin/kvsim sweep --verify > runs/results.csv
python analysis/compare.py runs/results.csv > runs/comparison.md
```

The [108 rows](examples/sweep.csv) cross three memory policies, three admission rules, three traffic regimes and four seeds. Within each trace every policy sees the same 240 requests. For each comparison, calculate a percentile within the trace, subtract the value from its matched baseline, then average the four differences. Pooling individual requests across seeds answers another question.

**Experiment A · change the cache.** Hold FIFO admission fixed. Replace private allocation with least-recently-used prefix retention.

| Traffic | Mean prefill saved | Mean change in p95 time to first token |
|---|---:|---:|
| Stable popular templates | 50.5% | −56.75 ticks |
| Hot templates change halfway through | 49.9% | −56.50 ticks |
| Unique prefixes | 0.0% | 0 ticks |

The last row is a negative control. A prefill saving there would warrant checking family identifiers and the conversion from page hits to tokens. See the [complete paired results](examples/comparison.md) for the corresponding frequency policy.

**Experiment B · change admission.** Keep LRU retention. The first-fit scheduler can bypass a blocked request within a bounded lookahead. On stable traffic its mean p95 falls by 2.25 ticks relative to FIFO while the mean prefill count *increases* by 72 tokens. In seed 42 the p95 actually rises from 44 to 46. Nine fewer page hits explain the entire extra 144 tokens of prefill in that trace.

The [reproduction guide](RESEARCH.md) includes the join and subtraction procedure. Four paired seeds provide a useful diagnostic. Every reported admission-only range includes zero, which limits the case for choosing a scheduler from that average alone.

### Inside the tick

The [scheduler](src/schedule.rs) defaults to a pool of 72 pages, 16 tokens per page, 128 work units per tick, prefill chunks of 32 and a decode cost of four units. Affinity considers up to 16 queued requests and selects the feasible one with the most ready hits. Ties follow queue order. At a head age of 40 ticks only the head can enter.

```mermaid
flowchart LR
    A["Arrivals"] --> B["Preview queue"]
    B --> C{"Feasible?"}
    C -->|Yes| D["Commit one plan"]
    D --> B
    C -->|No| E["Rotate active jobs"]
    E --> F["Release completed jobs"]
```

Each active request gets at most one visit per tick. Completing prefill consumes that visit. A fully warm prompt can decode on admission. When the remaining budget cannot fund the next decoder, the scheduler carries that request to the front of the next rotation. The implementation charges no CPU time for queue scans or eviction planning.

## Translating a device allowance into a trace

```sh
python analysis/memory.py --local-layers 32 --local-kv-heads 8 \
  --head-dim 128 --dtype-bits 16 --width 16 \
  --total-bytes 1073741824 --other-bytes 0
```

One layer holds 16 × 8 × 128 elements per K or V buffer. At two bytes per element that is 32 KiB. Two buffers across 32 layers make 2 MiB per physical page. A dedicated GiB therefore holds 512 pages, or 8,192 reserved token positions. Prompt tails can strand some of those positions.

Use the KV head count resident on the device. Subtract weights and runtime buffers first. [memory.py](analysis/memory.py) rounds each buffer separately before adding page metadata. If you change page width, repeat the conversion under the same byte allowance. Otherwise a seemingly better page width can simply be buying additional memory. The [memory guide](docs/memory.md) details the assumptions.

## What changes when a page has fewer bits?

The [precision study](precision/README.md) asks a separate numerical question. It serializes synthetic K and V pages and optimizes a per-page approximation to attention error. The optimizer has the same 151,936-byte budget as uniform four-bit storage in the default experiment. The Rust simulation continues to use fixed-size pages.

| Held-out query location | Uniform four-bit NRMSE | Mixed precision NRMSE |
|---|---:|---:|
| First quarter | 0.126 | 0.169 |
| Remaining three quarters | 0.126 | 0.602 |

The allocator was calibrated on early retrievals. It improved five of twelve matched seeds and none after the shift. A single page's error can also depend on changes to other pages through the softmax denominator. The [exhaustive counterexample](precision/tests/test_precision.py) checks this interaction directly. Review [the recorded results](precision/results.json) before extrapolating from a byte saving to model quality.

```sh
python -m pip install -r precision/requirements.txt
OPENBLAS_NUM_THREADS=1 python -m precision > runs/precision.json
python -m pytest -q precision/tests
```

## Verification

```sh
rustc --edition 2021 --test src/main.rs -o bin/tests
bin/tests
python -m unittest analysis.test_memory
python analysis/validate.py bin/kvsim
```

Start with the [single-request latency check](src/tests.rs), then enable `--verify` on a competing-reader trace. A separate [event sweep](analysis/validate.py) reconstructs pinned memory from admission and completion intervals across 27 traces. This catches accounting mistakes that survive a check of the final empty queue.

| Symptom | First place to inspect |
|---|---|
| A cold request decodes one tick early | Prefill completion and first-token boundaries in [schedule.rs](src/schedule.rs) |
| The pool is full but few pages are pinned | Idle residency and victim eligibility in [cache.rs](src/cache.rs) |
| A summary reports many pressure checks | Repeated queue-head previews within a tick, which can count the same request repeatedly |
| A new trace has unexpected reuse | Family IDs and shared lengths in the [workload parser](src/workload.rs) |

### Scope and provenance

The engine knows every final length before admission. It reserves to completion and omits preemption, growing decode allocations, network communication and real kernel timings. All supplied requests and tensors are synthetic. The repository was developed with AI assistance. For a deployment study, replace the workload distribution and calibrate work costs against measured device traces before interpreting an admission policy as a latency prediction.
