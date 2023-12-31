//! Summary and per-request CSV output.
use crate::schedule::{Config, Stats};

pub const SUMMARY:&str="seed,regime,policy,scheduler,pages,width,requests,end,busy_ticks,ttft_p50,ttft_p95,wait_p95,latency_p95,prefill_tokens,decode_tokens,decode_per_tick,hit_pages,shareable_pages,hit_rate,evictions,pressure_checks,flight_checks,backfills,peak_queue,peak_resident,mean_pinned,mean_pages_saved,mean_slack_tokens";

// Nearest rank over a nonempty empirical distribution.
pub fn percentile(mut data: Vec<u64>, p: usize) -> u64 {
    assert!(!data.is_empty() && (1..=100).contains(&p));
    let index = (p * data.len()).div_ceil(100) - 1;
    *data.select_nth_unstable(index).1
}

pub fn summary(c: &Config, s: &Stats, seed: u64, regime: &str) -> String {
    let first: Vec<_> = s.rows.iter().map(|r| r.first - r.arrival).collect();
    let latency = s.rows.iter().map(|r| r.finished - r.arrival).collect();
    let queue = s.rows.iter().map(|r| r.admitted - r.arrival).collect();
    let denominator = s.busy_ticks as f64;
    let start = s.rows.iter().map(|r| r.arrival).min().unwrap();
    let rate = s.decode_tokens as f64 / (s.end - start) as f64;
    let hits = s.hits as f64 / s.opportunities.max(1) as f64;
    let fields = vec![
        seed.to_string(),
        regime.to_owned(),
        c.policy.name().to_owned(),
        c.admission.name().to_owned(),
        c.pages.to_string(),
        c.width.to_string(),
        s.rows.len().to_string(),
        s.end.to_string(),
        s.busy_ticks.to_string(),
        percentile(first.clone(), 50).to_string(),
        percentile(first, 95).to_string(),
        percentile(queue, 95).to_string(),
        percentile(latency, 95).to_string(),
        s.prefill_tokens.to_string(),
        s.decode_tokens.to_string(),
        format!("{rate:.6}"),
        s.hits.to_string(),
        s.opportunities.to_string(),
        format!("{hits:.6}"),
        s.evicted.to_string(),
        s.pressure.to_string(),
        s.flight.to_string(),
        s.backfills.to_string(),
        s.peak_queue.to_string(),
        s.peak_pages.to_string(),
        format!("{:.6}", s.pin_time as f64 / denominator),
        format!("{:.6}", s.saved_time as f64 / denominator),
        format!("{:.6}", s.slack_time as f64 / denominator),
    ];
    fields.join(",")
}

pub fn details(s: &Stats) {
    println!("id,family,arrival,admitted,first,finished,wait,ttft,latency,hit_pages");
    let mut rows: Vec<_> = s.rows.iter().collect();
    rows.sort_by_key(|r| r.id);
    for r in rows {
        println!(
            "{},{},{},{},{},{},{},{},{},{}",
            r.id,
            r.family,
            r.arrival,
            r.admitted,
            r.first,
            r.finished,
            r.admitted - r.arrival,
            r.first - r.arrival,
            r.finished - r.arrival,
            r.hit_pages
        );
    }
}
