# Physical ownership and scheduling

## A page has two kinds of value

A page with live references is part of an admitted request’s reservation. An idle prefix page carries no active obligation, but can save future prefill. The cache keeps these concepts separate. Its occupied count includes idle pages. Its pinned count excludes them.

For a request with prompt length $P$, output length $D$, shareable prefix length $S$ and page width $B$, define

$$
L=\lceil(P+D)/B\rceil,\qquad H=\lfloor S/B\rfloor.
$$

The cache reserves $L-H$ private pages and holds a reference to each of the $H$ complete prefix pages. Every page key is a family ID and a zero-based depth. The family identifies the entire history up to that depth. A partial boundary page remains private, even if some of its tokens match. The private policy sets the reused depth to zero.

With disjoint physical pages for distinct keys, live logical demand is

$$
\sum_j L_j = N_{private} + N_{pinned\ shared} +
\sum_{p\in shared}\max(0,refs_p-1).
$$

The last term counts real-time sharing savings. A page may be a cache hit after all previous readers have left. That hit saves computation without contributing to concurrent sharing.

## Prefix lifecycle

```mermaid
stateDiagram-v2
    [*] --> Building: cold admission
    Building --> Pinned: prefill complete
    Pinned --> Pinned: acquire or release a reader
    Pinned --> Idle: last reader finishes
    Idle --> Pinned: reuse
    Idle --> [*]: eviction
```

When a prefix is still building, another request needing that key cannot enter. Newly computed prefix pages become visible together at the end of prefill. The next admission phase can then use them. A request may have some cached pages and some cold ones. The engine allows holes because a cached page’s key identifies its causal history independently of the current residency of its ancestors. Real systems with contiguous-prefix lookup may achieve fewer hits.

## Admission is a transaction

1. Inspect the requested keys and return an in-flight conflict if a required page is unpublished.
2. Count the missing pages and private reservation. Determine how many resident pages must leave.
3. Exclude every live page and every idle hit required by the candidate. Sort the remaining idle pages by recency or frequency.
4. Refuse admission if there are too few victims. Until this point the preview has changed no state.
5. For the selected candidate, release victims and create missing pages. Increment reference counts, update timestamps and reserve private pages before reconsidering the queue.

LRU records admission, publication and release touches. Frequency counts admissions since insertion, breaks ties by touch time and forgets the count on eviction. Both use the ordered page key for deterministic final ties. Candidate selection and commit run synchronously. A concurrent implementation would require synchronization or validation after speculative planning.

## Scheduler tick

Admit pending arrivals in order of time and request ID. FIFO considers only the head. First-fit scans until one candidate works. Affinity selects the feasible candidate with the most ready pages and breaks ties by queue order. Repeat admission after each successful commit. Once the head reaches the age threshold the scheduler temporarily restricts admission to that head.

Visit each active request at most once in rotating order. Prefill may consume up to the configured chunk, one unit per cold token. Decode consumes a fixed number of units and produces one token. A request completing prefill cannot decode until the next tick. A fully warm prompt can decode on admission. If the remaining budget cannot fund the next decoder, that request starts the next tick. Completed requests release their reservations at the end of their visit.

Every admitted request reserves its final length. A positive budget that can pay one decode step guarantees progress on a nonempty active queue. With no active requests all residual pages are evictable. A request too large for the entire pool is rejected before simulation.

## Complexity

For $M$ resident prefix keys, $H$ requested prefix pages and $Q$ candidate requests, preview costs up to $O(Q(H\log M + M\log M))$ per admission decision when victim sorting is needed. A tick may contain several decisions. This intentionally transparent implementation prioritizes repeatability and inspectable invariants. It does not model scheduler CPU overhead.
