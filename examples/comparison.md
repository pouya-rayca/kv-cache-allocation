# Paired simulation results

Changes relative to private allocation with FIFO admission, averaged over workload seeds. Negative first-token deltas indicate earlier service. The range spans the observed per-seed deltas.

| Regime | Pages × width | Requests | Policy | Admission | Seeds | Mean p95 delta | Range | Prefill saved |
|---|---|---:|---|---|---:|---:|---:|---:|
| shift | 72 × 16 | 240 | frequency | affinity | 4 | -58.00 | -89 to -40 | 50.3% |
| shift | 72 × 16 | 240 | frequency | fifo | 4 | -56.25 | -89 to -38 | 50.1% |
| shift | 72 × 16 | 240 | frequency | fit | 4 | -58.50 | -87 to -40 | 50.0% |
| shift | 72 × 16 | 240 | lru | affinity | 4 | -58.25 | -89 to -40 | 50.1% |
| shift | 72 × 16 | 240 | lru | fifo | 4 | -56.50 | -90 to -38 | 49.9% |
| shift | 72 × 16 | 240 | lru | fit | 4 | -58.50 | -88 to -40 | 49.8% |
| shift | 72 × 16 | 240 | private | affinity | 4 | -2.75 | -11 to 5 | 0.0% |
| shift | 72 × 16 | 240 | private | fifo | 4 | 0.00 | 0 to 0 | 0.0% |
| shift | 72 × 16 | 240 | private | fit | 4 | -2.75 | -11 to 5 | 0.0% |
| stationary | 72 × 16 | 240 | frequency | affinity | 4 | -58.00 | -89 to -40 | 50.6% |
| stationary | 72 × 16 | 240 | frequency | fifo | 4 | -56.50 | -89 to -39 | 50.7% |
| stationary | 72 × 16 | 240 | frequency | fit | 4 | -59.00 | -87 to -42 | 50.5% |
| stationary | 72 × 16 | 240 | lru | affinity | 4 | -58.25 | -89 to -40 | 50.5% |
| stationary | 72 × 16 | 240 | lru | fifo | 4 | -56.75 | -90 to -39 | 50.5% |
| stationary | 72 × 16 | 240 | lru | fit | 4 | -59.00 | -88 to -42 | 50.1% |
| stationary | 72 × 16 | 240 | private | affinity | 4 | -2.75 | -11 to 5 | 0.0% |
| stationary | 72 × 16 | 240 | private | fifo | 4 | 0.00 | 0 to 0 | 0.0% |
| stationary | 72 × 16 | 240 | private | fit | 4 | -2.75 | -11 to 5 | 0.0% |
| unique | 72 × 16 | 240 | frequency | affinity | 4 | -2.75 | -11 to 5 | 0.0% |
| unique | 72 × 16 | 240 | frequency | fifo | 4 | 0.00 | 0 to 0 | 0.0% |
| unique | 72 × 16 | 240 | frequency | fit | 4 | -2.75 | -11 to 5 | 0.0% |
| unique | 72 × 16 | 240 | lru | affinity | 4 | -2.75 | -11 to 5 | 0.0% |
| unique | 72 × 16 | 240 | lru | fifo | 4 | 0.00 | 0 to 0 | 0.0% |
| unique | 72 × 16 | 240 | lru | fit | 4 | -2.75 | -11 to 5 | 0.0% |
| unique | 72 × 16 | 240 | private | affinity | 4 | -2.75 | -11 to 5 | 0.0% |
| unique | 72 × 16 | 240 | private | fifo | 4 | 0.00 | 0 to 0 | 0.0% |
| unique | 72 × 16 | 240 | private | fit | 4 | -2.75 | -11 to 5 | 0.0% |
