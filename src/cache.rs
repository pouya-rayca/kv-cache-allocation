//! Physical pages, single-flight prefix publication and hard decode reservations.
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone)]
pub struct Request {
    pub id: u64,
    pub arrival: u64,
    pub family: u64,
    pub shared: u64,
    pub prompt: u64,
    pub output: u64,
}

impl Request {
    pub fn pages(&self, width: u64) -> usize {
        (self.prompt + self.output).div_ceil(width) as usize
    }
    pub fn shareable(&self, width: u64) -> usize {
        (self.shared / width) as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    Private,
    Lru,
    Frequency,
}

impl Policy {
    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "private" => Ok(Self::Private),
            "lru" => Ok(Self::Lru),
            "frequency" => Ok(Self::Frequency),
            _ => Err(format!("unknown policy {name}")),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Lru => "lru",
            Self::Frequency => "frequency",
        }
    }
}

// A family determines its entire canonical token stream. Every reusable
// page is keyed by its causal history, represented by family and depth.
type Key = (u64, usize);
#[derive(Debug)]
struct Page {
    refs: usize,
    ready: bool,
    touched: u64,
    uses: u64,
}

#[derive(Debug)]
pub struct Lease {
    keys: Vec<Key>,
    private: usize,
    pub hits: usize,
    pub cold_tokens: u64,
}

#[derive(Clone, Debug)]
pub struct Plan {
    keys: Vec<Key>,
    new_keys: Vec<Key>,
    hits: usize,
    private: usize,
    evict: Vec<Key>,
}

impl Plan {
    pub fn hits(&self) -> usize {
        self.hits
    }
}

#[derive(Debug, PartialEq)]
pub enum Block {
    InFlight,
    Pressure,
}

#[derive(Debug)]
pub struct Cache {
    width: u64,
    capacity: usize,
    policy: Policy,
    shared: BTreeMap<Key, Page>,
    private: usize,
    pub evictions: u64,
    pub hits: u64,
    pub opportunities: u64,
}

impl Cache {
    pub fn new(width: u64, capacity: usize, policy: Policy) -> Self {
        assert!(width > 0 && capacity > 0);
        Self {
            width,
            capacity,
            policy,
            shared: BTreeMap::new(),
            private: 0,
            evictions: 0,
            hits: 0,
            opportunities: 0,
        }
    }
    pub fn occupied(&self) -> usize {
        self.private + self.shared.len()
    }
    pub fn pinned(&self) -> usize {
        self.private + self.shared.values().filter(|p| p.refs > 0).count()
    }
    pub fn shared_savings(&self) -> usize {
        self.shared.values().map(|p| p.refs.saturating_sub(1)).sum()
    }
    pub fn width(&self) -> u64 {
        self.width
    }

    // Candidate evaluation cannot mutate recency or evict cached state.
    pub fn preview(&self, r: &Request) -> Result<Plan, Block> {
        let pages = r.pages(self.width);
        if pages > self.capacity {
            return Err(Block::Pressure);
        }
        let count = if self.policy == Policy::Private {
            0
        } else {
            r.shareable(self.width)
        };
        let keys: Vec<_> = (0..count).map(|d| (r.family, d)).collect();
        let private = pages - count;
        let mut new_keys = Vec::new();
        for &key in &keys {
            match self.shared.get(&key) {
                Some(page) if !page.ready => return Err(Block::InFlight),
                Some(_) => {}
                None => new_keys.push(key),
            }
        }
        let needed = (self.occupied() + new_keys.len() + private).saturating_sub(self.capacity);
        let mut evict = Vec::new();
        if needed > 0 {
            let mut candidates = Vec::new();
            for (&key, page) in &self.shared {
                if page.refs > 0 || key.0 == r.family && key.1 < count {
                    continue;
                }
                let frequency = if self.policy == Policy::Frequency {
                    page.uses
                } else {
                    0
                };
                candidates.push((frequency, page.touched, key));
            }
            if candidates.len() < needed {
                return Err(Block::Pressure);
            }
            candidates.sort_unstable();
            evict.extend(candidates[..needed].iter().map(|v| v.2));
        }
        Ok(Plan {
            hits: keys.len() - new_keys.len(),
            keys,
            new_keys,
            private,
            evict,
        })
    }

    // Called immediately after the scheduler chooses a plan in this tick.
    pub fn commit(&mut self, r: &Request, plan: Plan, time: u64) -> Lease {
        for key in plan.evict {
            let page = self.shared.remove(&key).expect("eviction victim absent");
            assert!(page.ready && page.refs == 0);
            self.evictions += 1;
        }
        for key in plan.new_keys {
            let old = self.shared.insert(
                key,
                Page {
                    refs: 0,
                    ready: false,
                    touched: time,
                    uses: 0,
                },
            );
            assert!(old.is_none());
        }
        for key in &plan.keys {
            let page = self.shared.get_mut(key).unwrap();
            page.refs += 1;
            page.uses += 1;
            page.touched = time;
        }
        self.private += plan.private;
        self.hits += plan.hits as u64;
        self.opportunities += r.shareable(self.width) as u64;
        assert!(self.occupied() <= self.capacity);
        Lease {
            keys: plan.keys,
            private: plan.private,
            hits: plan.hits,
            cold_tokens: r.prompt - plan.hits as u64 * self.width,
        }
    }

    pub fn publish(&mut self, l: &Lease, time: u64) {
        for key in &l.keys {
            let page = self.shared.get_mut(key).unwrap();
            page.ready = true;
            page.touched = time;
        }
    }

    pub fn release(&mut self, l: Lease, time: u64) {
        self.private = self.private.checked_sub(l.private).unwrap();
        for key in l.keys {
            let page = self.shared.get_mut(&key).unwrap();
            assert!(page.ready);
            page.refs = page.refs.checked_sub(1).unwrap();
            page.touched = time;
        }
    }

    // Independent reconstruction from active leases, including in-flight owners.
    pub fn check<'a>(&self, active: impl Iterator<Item = &'a Lease>) {
        let mut counts = BTreeMap::new();
        let mut private = 0;
        for lease in active {
            private += lease.private;
            assert_eq!(
                lease.keys.iter().collect::<BTreeSet<_>>().len(),
                lease.keys.len()
            );
            for key in &lease.keys {
                *counts.entry(*key).or_insert(0usize) += 1;
            }
        }
        assert_eq!(self.private, private);
        for (key, page) in &self.shared {
            assert_eq!(counts.remove(key).unwrap_or(0), page.refs);
            if !page.ready {
                assert_eq!(page.refs, 1)
            }
        }
        assert!(counts.is_empty());
        assert!(self.pinned() <= self.occupied() && self.occupied() <= self.capacity);
    }
}
