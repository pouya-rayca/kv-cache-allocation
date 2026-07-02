# How prefix reuse changes a paged KV-cache scheduler

A burst of requests arrives with the same system prompt. The first request is still computing it. Should the next request wait for those pages, or should the scheduler admit a different family that fits right now?

This CPU simulation studies that decision at the level of **physical memory pages, request queues and prefill work**. A Rust engine models reservations, prefix publication, eviction and continuous admission. A separate Python replay reconstructs pinned memory from completed request intervals. The simulator requires no model weights, CUDA runtime or third-party packages.

**[Study guide · Can faster admission require more prefill work?](RESEARCH.md)**

With LRU caching fixed, admitting a request that fits reduces mean p95 time to first token by 2.25 ticks on stationary traffic. It also adds 72 prefill tokens per trace. Individual seeds reverse the latency comparison.

## When should an attention head spend more bytes on a page?

The [precision study](precision/results.json) packs actual key and value pages, then measures attention error when query locations shift. A tiny exhaustive search shows where adding single-page errors can choose the wrong schedule. These measurements cover encoded bytes and numerical error on synthetic tensors.

[Mixed-precision allocation and retrieval shift](precision/README.md) · [Study implementation](precision/)

```mermaid
flowchart LR
    A["Arrival trace"] --> B["Admission queue"]
    B --> C{"Available pages?"}
    C -->|"No"| B
    C -->|"Yes"| D["Pin hits and reserve missing pages"]
    D --> E["Chunked prefill"]
    E --> F["Publish reusable prefix"]
    F --> G["Decode one token per visit"]
    G --> H["Release reservation"]
    H --> I["Idle prefix cache"]
    I --> C
```

## A result to reproduce

The default experiment compares three memory policies and three admission rules across three traffic regimes and four paired seeds. Each trace contains 240 requests. Keeping FIFO admission fixed isolates the effect of replacing private allocation with a least-recently-used prefix cache.

| Traffic | Mean prefill tokens saved | Mean change in p95 time to first token |
| --- | ---: | ---: |
| Stable popular templates | 50.5% | −56.75 ticks |
| Popular templates change halfway through | 49.9% | −56.50 ticks |
| Every prefix is unique | 0.0% | 0 ticks |

These are synthetic simulation results. Ticks are abstract units of work. The unique-prefix condition is a negative control. A reduction in prefill there would point to a bug in prefix identity or accounting.

[Full paired results](examples/comparison.md) · [Raw sweep](examples/sweep.csv) · [Experiment design](docs/experiment.md)

## Run the engine

Use Rust 1.75 or later with a working linker and Python 3.11 or later. No Cargo registry or package installation is needed.

```sh
mkdir -p bin runs
rustc --edition 2021 -O src/main.rs -o bin/kvsim
bin/kvsim run --pages 4 --verify --details < examples/tiny.csv
bin/kvsim generate --regime shift --count 240 --seed 42 > runs/trace.csv
bin/kvsim run --policy lru --scheduler affinity --verify < runs/trace.csv
bin/kvsim sweep --verify > runs/results.csv
python analysis/compare.py runs/results.csv > runs/comparison.md
```

Use `bin/kvsim --help` for resource flags. The [trace format](docs/trace.md) defines the time boundaries and output fields. The [memory guide](docs/memory.md) translates a device budget into physical pages.

## Check the invariants

```sh
rustc --edition 2021 --test src/main.rs -o bin/tests
bin/tests
python -m unittest analysis.test_memory
python analysis/validate.py bin/kvsim
```

The [Rust tests](src/tests.rs) include a closed-form single-request latency check, competing readers of one prefix, reservation pressure and an eviction-order counterexample. During a verified run the allocator reconstructs reference counts at every tick. The [independent replay](analysis/validate.py) compares 27 traces using a separate event-sweep algorithm.

## Implementation map

| Component | Purpose |
| --- | --- |
| [Physical cache](src/cache.rs) | Preview a placement, protect required hits, select victims, update reference counts |
| [Scheduler](src/schedule.rs) | Bound queue lookahead, limit starvation and distribute prefill and decode work |
| [Workloads](src/workload.rs) | Parse CSV and generate matched burst arrivals |
| [Reporting](src/report.rs) | Compute request percentiles and time-weighted occupancy |
| [Memory arithmetic](analysis/memory.py) | Account for local KV heads, layer count, bit packing and alignment |
| [Allocator design](docs/allocator.md) | State transitions and conservation laws |

## What this model leaves out

The simulator knows final output lengths when admitting requests and reserves enough pages for completion. There is no mid-decode growth failure, speculative execution, preemption, tensor arithmetic or communication model. No real prompt contents are processed. Use this implementation to compare policy behavior under explicit assumptions. Hardware throughput and service-level targets require measured traces and calibrated execution costs.

## Provenance

This project was developed with AI assistance. The supplied workloads are synthetic.
