//! Deterministic discrete-time simulation. Each tick has a weighted work budget.
use crate::cache::{Block, Cache, Lease, Plan, Policy, Request};
use std::collections::{BTreeSet, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Admission {
    Fifo,
    Fit,
    Affinity,
}

impl Admission {
    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "fifo" => Ok(Self::Fifo),
            "fit" => Ok(Self::Fit),
            "affinity" => Ok(Self::Affinity),
            _ => Err(format!("unknown scheduler {name}")),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Fifo => "fifo",
            Self::Fit => "fit",
            Self::Affinity => "affinity",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub pages: usize,
    pub width: u64,
    pub budget: u64,
    pub chunk: u64,
    pub decode_cost: u64,
    pub lookahead: usize,
    pub starvation: u64,
    pub admission: Admission,
    pub policy: Policy,
    pub verify: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            pages: 72,
            width: 16,
            budget: 128,
            chunk: 32,
            decode_cost: 4,
            lookahead: 16,
            starvation: 40,
            admission: Admission::Affinity,
            policy: Policy::Lru,
            verify: false,
        }
    }
}

#[derive(Debug)]
struct Job {
    r: Request,
    admitted: u64,
    lease: Lease,
    remaining: u64,
    produced: u64,
    first: Option<u64>,
}

#[derive(Debug)]
pub struct Completed {
    pub id: u64,
    pub family: u64,
    pub arrival: u64,
    pub admitted: u64,
    pub first: u64,
    pub finished: u64,
    pub hit_pages: usize,
}

#[derive(Default, Debug)]
pub struct Stats {
    pub rows: Vec<Completed>,
    pub end: u64,
    pub busy_ticks: u64,
    pub decode_tokens: u64,
    pub prefill_tokens: u64,
    pub hits: u64,
    pub opportunities: u64,
    pub evicted: u64,
    pub pressure: u64,
    pub flight: u64,
    pub backfills: u64,
    pub peak_pages: usize,
    pub peak_queue: usize,
    pub pin_time: u64,
    pub saved_time: u64,
    pub slack_time: u64,
}

fn select(
    c: &Config,
    cache: &Cache,
    waiting: &VecDeque<Request>,
    now: u64,
    stats: &mut Stats,
) -> Option<(usize, Plan)> {
    let strict = c.admission == Admission::Fifo || now - waiting.front()?.arrival >= c.starvation;
    let limit = if strict { 1 } else { c.lookahead };
    let mut best: Option<(usize, Plan)> = None;
    for (i, r) in waiting.iter().take(limit).enumerate() {
        match cache.preview(r) {
            Ok(plan) => {
                let improves = best
                    .as_ref()
                    .map(|(_, b)| plan.hits() > b.hits())
                    .unwrap_or(true);
                if improves {
                    best = Some((i, plan))
                }
                if c.admission != Admission::Affinity {
                    break;
                }
            }
            Err(block) if i == 0 => match block {
                Block::Pressure => stats.pressure += 1,
                Block::InFlight => stats.flight += 1,
            },
            Err(_) => {}
        }
    }
    best
}

fn validate(requests: &[Request], c: &Config) -> Result<(), String> {
    if requests.is_empty() {
        return Err("empty workload".into());
    }
    if c.pages == 0
        || c.pages > 1_000_000
        || c.width == 0
        || c.width > 1_000_000
        || c.lookahead == 0
        || c.chunk == 0
        || c.decode_cost == 0
        || c.budget < c.decode_cost
    {
        return Err("invalid resource configuration".into());
    }
    let mut ids = BTreeSet::new();
    let mut work = 0u64;
    for r in requests {
        if !ids.insert(r.id) {
            return Err(format!("duplicate request {}", r.id));
        }
        if r.prompt == 0
            || r.output == 0
            || r.shared > r.prompt
            || r.prompt > 1_000_000
            || r.output > 1_000_000
            || r.arrival > 1_000_000_000
        {
            return Err(format!("bad request {}", r.id));
        }
        if r.pages(c.width) > c.pages {
            return Err(format!("request {} exceeds the physical page pool", r.id));
        }
        work += r.prompt + r.output;
        if work > 50_000_000 {
            return Err("workload exceeds simulation limit".into());
        }
    }
    Ok(())
}

pub fn simulate(requests: &[Request], c: &Config) -> Result<Stats, String> {
    validate(requests, c)?;
    let mut ordered = requests.to_vec();
    ordered.sort_by_key(|r| (r.arrival, r.id));
    let mut arrivals = VecDeque::from(ordered);
    let mut waiting = VecDeque::new();
    let mut active = VecDeque::<Job>::new();
    let mut cache = Cache::new(c.width, c.pages, c.policy);
    let mut stats = Stats::default();
    let mut now = 0;
    while !arrivals.is_empty() || !waiting.is_empty() || !active.is_empty() {
        if active.is_empty() && waiting.is_empty() {
            now = arrivals.front().unwrap().arrival;
        }
        while arrivals.front().is_some_and(|r| r.arrival <= now) {
            waiting.push_back(arrivals.pop_front().unwrap());
        }
        stats.peak_queue = stats.peak_queue.max(waiting.len());
        while let Some((index, plan)) = select(c, &cache, &waiting, now, &mut stats) {
            if index != 0 {
                stats.backfills += 1
            }
            let r = waiting.remove(index).unwrap();
            let lease = cache.commit(&r, plan, now);
            let remaining = lease.cold_tokens;
            active.push_back(Job {
                r,
                admitted: now,
                lease,
                remaining,
                produced: 0,
                first: None,
            });
        }
        if active.is_empty() {
            return Err("admission stalled with an idle cache".into());
        }
        if c.verify {
            cache.check(active.iter().map(|j| &j.lease))
        }
        stats.peak_pages = stats.peak_pages.max(cache.occupied());
        stats.busy_ticks += 1;
        stats.pin_time += cache.pinned() as u64;
        stats.saved_time += cache.shared_savings() as u64;
        // Measure only final-page alignment slack. Decode headroom is a reservation.
        stats.slack_time += active
            .iter()
            .map(|j| j.r.pages(cache.width()) as u64 * c.width - j.r.prompt - j.r.output)
            .sum::<u64>();

        let mut budget = c.budget;
        let before = active.len();
        for _ in 0..before {
            let mut job = active.pop_front().unwrap();
            let cost = if job.remaining > 0 { 1 } else { c.decode_cost };
            if budget < cost {
                // Do not skip a decoder indefinitely when small prefill jobs are available.
                active.push_front(job);
                break;
            }
            if job.remaining > 0 {
                let batch = c.chunk.min(job.remaining).min(budget);
                budget -= batch;
                stats.prefill_tokens += batch;
                job.remaining -= batch;
                if job.remaining == 0 {
                    cache.publish(&job.lease, now + 1)
                }
            } else {
                budget -= c.decode_cost;
                stats.decode_tokens += 1;
                job.produced += 1;
                job.first.get_or_insert(now + 1);
            }
            if job.produced == job.r.output {
                stats.rows.push(Completed {
                    id: job.r.id,
                    family: job.r.family,
                    arrival: job.r.arrival,
                    admitted: job.admitted,
                    first: job.first.unwrap(),
                    finished: now + 1,
                    hit_pages: job.lease.hits,
                });
                cache.release(job.lease, now + 1);
            } else {
                active.push_back(job)
            }
        }
        now += 1;
    }
    cache.check(std::iter::empty());
    stats.hits = cache.hits;
    stats.opportunities = cache.opportunities;
    stats.evicted = cache.evictions;
    stats.end = now;
    if c.verify {
        assert_eq!(stats.rows.len(), requests.len());
        assert_eq!(
            stats.decode_tokens,
            requests.iter().map(|r| r.output).sum::<u64>()
        );
        assert_eq!(
            stats.prefill_tokens + stats.hits * c.width,
            requests.iter().map(|r| r.prompt).sum::<u64>()
        );
    }
    Ok(stats)
}
