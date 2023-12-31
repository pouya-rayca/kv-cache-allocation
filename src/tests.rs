use super::*;
use cache::{Block, Cache, Request};

fn example(id: u64, family: u64) -> Request {
    Request {
        id,
        arrival: 0,
        family,
        shared: 16,
        prompt: 20,
        output: 8,
    }
}

#[test]
fn same_prefix_waits_for_publication() {
    let a = example(1, 1);
    let b = example(2, 1);
    let mut cache = Cache::new(16, 3, Policy::Lru);
    let first = cache.commit(&a, cache.preview(&a).unwrap(), 0);
    assert_eq!(cache.preview(&b).unwrap_err(), Block::InFlight);
    cache.publish(&first, 1);
    let second = cache.commit(&b, cache.preview(&b).unwrap(), 1);
    assert_eq!(second.cold_tokens, 4);
    assert_eq!(cache.shared_savings(), 1);
    assert_eq!(cache.pinned(), 3);
    cache.check([&first, &second].into_iter());
    cache.release(first, 2);
    cache.publish(&second, 3);
    cache.release(second, 4);
    assert_eq!(cache.occupied(), 1);
    assert_eq!(cache.pinned(), 0);
}

#[test]
fn a_rejected_plan_does_not_evict() {
    let a = example(1, 1);
    let mut cache = Cache::new(16, 2, Policy::Lru);
    let lease = cache.commit(&a, cache.preview(&a).unwrap(), 0);
    cache.publish(&lease, 1);
    assert_eq!(cache.preview(&example(2, 2)).unwrap_err(), Block::Pressure);
    assert_eq!(cache.evictions, 0);
    assert_eq!(cache.occupied(), 2);
    cache.release(lease, 2);
    let b = example(2, 2);
    let plan = cache.preview(&b).unwrap();
    assert_eq!(cache.evictions, 0);
    cache.commit(&b, plan, 3);
    assert_eq!(cache.evictions, 1);
}

#[test]
fn incomplete_prefix_is_private() {
    let mut a = example(1, 1);
    a.shared = 15;
    let mut cache = Cache::new(16, 2, Policy::Frequency);
    let lease = cache.commit(&a, cache.preview(&a).unwrap(), 0);
    cache.publish(&lease, 1);
    cache.release(lease, 2);
    assert_eq!(cache.occupied(), 0);
    assert_eq!(cache.opportunities, 0);
}

#[test]
fn eviction_order_depends_on_frequency() {
    for policy in [Policy::Lru, Policy::Frequency] {
        let mut cache = Cache::new(16, 3, policy);
        for (i, family) in [1, 1, 1, 2, 3].into_iter().enumerate() {
            let a = example(i as u64, family);
            let lease = cache.commit(&a, cache.preview(&a).unwrap(), i as u64);
            cache.publish(&lease, i as u64);
            cache.release(lease, i as u64);
        }
        assert_eq!(
            cache.preview(&example(9, 1)).unwrap().hits(),
            usize::from(policy == Policy::Frequency)
        );
    }
}

#[test]
fn private_service_matches_closed_form() {
    for length in 1..100 {
        let r = Request {
            arrival: 17,
            prompt: length,
            shared: 0,
            ..example(7, 3)
        };
        let c = Config {
            budget: 8,
            chunk: 12,
            verify: true,
            ..Config::default()
        };
        let s = simulate(&[r], &c).unwrap();
        assert_eq!(s.rows[0].first, 17 + length.div_ceil(8) + 1);
        assert_eq!(s.end, 17 + length.div_ceil(8) + 8);
    }
}

#[test]
fn full_hit_decodes_immediately() {
    let a = Request {
        prompt: 16,
        ..example(1, 1)
    };
    let b = Request {
        id: 2,
        arrival: 20,
        ..a.clone()
    };
    let s = simulate(&[a, b], &Config::default()).unwrap();
    assert_eq!(s.rows[1].first, 21);
    assert_eq!(s.prefill_tokens, 16);
}

#[test]
fn single_page_pool_serializes_jobs() {
    let jobs: Vec<_> = (0..4)
        .map(|id| Request {
            prompt: 8,
            shared: 0,
            ..example(id, id)
        })
        .collect();
    let s = simulate(
        &jobs,
        &Config {
            pages: 1,
            verify: true,
            ..Config::default()
        },
    )
    .unwrap();
    assert_eq!(s.end, 4 * 9);
    assert_eq!(s.peak_pages, 1);
    assert_eq!(s.rows[3].admitted, 27);
}

#[test]
fn pressure_backfills_until_age_threshold() {
    let big = Request {
        shared: 0,
        prompt: 32,
        ..example(0, 0)
    };
    let second = Request {
        id: 1,
        ..big.clone()
    };
    let small = Request {
        id: 2,
        shared: 0,
        prompt: 3,
        ..example(2, 2)
    };
    let jobs = [big, second, small];
    for age in [0, 50] {
        let s = simulate(
            &jobs,
            &Config {
                pages: 4,
                admission: Admission::Fit,
                starvation: age,
                ..Config::default()
            },
        )
        .unwrap();
        assert_eq!(s.backfills, u64::from(age > 0));
    }
}

#[test]
fn full_sweep_conserves_tokens_and_reservations() {
    for seed in 0..10 {
        let jobs = workload::generate(seed, 40, "shift").unwrap();
        for policy in [Policy::Private, Policy::Lru, Policy::Frequency] {
            for admission in [Admission::Fifo, Admission::Fit, Admission::Affinity] {
                let cfg = Config {
                    policy,
                    admission,
                    pages: 20,
                    budget: 11,
                    verify: true,
                    ..Config::default()
                };
                let s = simulate(&jobs, &cfg).unwrap();
                assert!(s.peak_pages <= cfg.pages);
                assert_eq!(s.rows.len(), jobs.len());
                let mut ids = std::collections::BTreeSet::new();
                for row in s.rows {
                    assert!(ids.insert(row.id));
                    assert!(
                        row.arrival <= row.admitted
                            && row.admitted < row.first
                            && row.first <= row.finished
                    );
                }
            }
        }
    }
}

#[test]
fn unique_prefix_cannot_save_prefill() {
    let jobs = workload::generate(1, 90, "unique").unwrap();
    let s = simulate(&jobs, &Config::default()).unwrap();
    assert_eq!(s.hits, 0);
    assert_eq!(s.saved_time, 0);
}

#[test]
fn bad_records_fail_before_simulation() {
    let c = Config::default();
    let a = example(1, 1);
    assert!(simulate(&[a.clone(), a.clone()], &c).is_err());
    for r in [
        Request {
            shared: 21,
            ..a.clone()
        },
        Request {
            output: 0,
            ..a.clone()
        },
        Request {
            prompt: 100000,
            ..a.clone()
        },
    ] {
        assert!(simulate(&[r], &c).is_err());
    }
    for bad in ["1,2,3", "a,2,3,4,5,6", "1,-3,4,5,6,7"] {
        assert!(workload::read(bad.as_bytes()).is_err());
    }
}

#[test]
fn invalid_simulation_budgets_are_rejected() {
    let a = [example(0, 1)];
    for c in [
        Config {
            budget: 3,
            ..Config::default()
        },
        Config {
            width: 0,
            ..Config::default()
        },
        Config {
            lookahead: 0,
            ..Config::default()
        },
    ] {
        assert!(simulate(&a, &c).is_err());
    }
}

#[test]
fn summary_matches_header() {
    let cfg = Config::default();
    let s = simulate(&[example(1, 0)], &cfg).unwrap();
    assert_eq!(
        report::summary(&cfg, &s, 0, "trace").split(',').count(),
        report::SUMMARY.split(',').count()
    );
    assert_eq!(report::percentile((1..=20).collect(), 95), 19);
}
