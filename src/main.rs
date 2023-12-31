//! Dependency-free KV-cache allocation and serving scheduler simulator.
mod cache;
mod report;
mod schedule;
#[cfg(test)]
mod tests;
mod workload;

use cache::Policy;
use schedule::{simulate, Admission, Config};
use std::env;
use std::io;

const HELP: &str = r#"Usage:
  kvsim generate [--count N] [--seed N] [--regime stationary|shift|unique]
  kvsim run [resource flags] [--policy private|lru|frequency]
            [--scheduler fifo|fit|affinity] [--verify] [--details] < trace.csv
  kvsim sweep [--count N] [--seed N] [--replicas N] [resource flags] [--verify]

Resource flags:
  --pages N         physical pages (72)
  --width N         tokens per physical page (16)
  --budget N        work units per tick (128)
  --chunk N         maximum prefill tokens per job per tick (32)
  --decode-cost N   work per decoded token (4)
  --lookahead N     eligible queue positions for non-FIFO admission (16)
  --starvation N    ticks before the oldest request forces FIFO (40)

Sweep crosses all policies, admission rules and trace regimes. Each replica
shares the same generated request times and lengths across all conditions."#;

struct Arguments {
    command: String,
    config: Config,
    seed: u64,
    count: usize,
    replicas: usize,
    regime: String,
    details: bool,
}

fn parse(args: Vec<String>) -> Result<Arguments, String> {
    let mut iter = args.into_iter();
    let command = iter.next().ok_or("missing command")?;
    if !matches!(command.as_str(), "run" | "sweep" | "generate") {
        return Err(format!("unknown command {command}"));
    }
    let mut config = Config::default();
    let mut seed = 42;
    let mut count = 240;
    let mut replicas = 4;
    let mut regime = "shift".to_owned();
    let mut details = false;
    while let Some(flag) = iter.next() {
        if flag == "--details" && command == "run" {
            details = true;
            continue;
        }
        if flag == "--verify" && command != "generate" {
            config.verify = true;
            continue;
        }
        let value = iter
            .next()
            .ok_or_else(|| format!("missing value for {flag}"))?;
        macro_rules! number {
            () => {
                value
                    .parse()
                    .map_err(|_| format!("invalid number for {flag}"))?
            };
        }
        match flag.as_str() {
            "--seed" if command != "run" => seed = number!(),
            "--count" if command != "run" => count = number!(),
            "--replicas" if command == "sweep" => replicas = number!(),
            "--regime" if command == "generate" => regime = value,
            "--policy" if command == "run" => config.policy = Policy::parse(&value)?,
            "--scheduler" if command == "run" => config.admission = Admission::parse(&value)?,
            "--pages" if command != "generate" => config.pages = number!(),
            "--width" if command != "generate" => config.width = number!(),
            "--budget" if command != "generate" => config.budget = number!(),
            "--chunk" if command != "generate" => config.chunk = number!(),
            "--decode-cost" if command != "generate" => config.decode_cost = number!(),
            "--lookahead" if command != "generate" => config.lookahead = number!(),
            "--starvation" if command != "generate" => config.starvation = number!(),
            _ => return Err(format!("unsupported option {flag} for {command}")),
        }
    }
    if !(1..=128).contains(&replicas) {
        return Err("replicas must be between 1 and 128".into());
    }
    Ok(Arguments {
        command,
        config,
        seed,
        count,
        replicas,
        regime,
        details,
    })
}

fn run(args: Arguments) -> Result<(), String> {
    let mut config = args.config;
    match args.command.as_str() {
        "generate" => {
            let rows = workload::generate(args.seed, args.count, &args.regime)?;
            println!("{}", workload::HEADER);
            for r in rows {
                println!(
                    "{},{},{},{},{},{}",
                    r.id, r.arrival, r.family, r.shared, r.prompt, r.output
                );
            }
        }
        "run" => {
            let rows = workload::read(io::stdin().lock())?;
            let result = simulate(&rows, &config)?;
            if args.details {
                report::details(&result)
            } else {
                println!("{}", report::SUMMARY);
                println!("{}", report::summary(&config, &result, 0, "trace"));
            }
        }
        "sweep" => {
            println!("{}", report::SUMMARY);
            for offset in 0..args.replicas {
                let seed = args
                    .seed
                    .checked_add(offset as u64)
                    .ok_or("seed overflow")?;
                for regime in ["stationary", "shift", "unique"] {
                    let rows = workload::generate(seed, args.count, regime)?;
                    for policy in [Policy::Private, Policy::Lru, Policy::Frequency] {
                        for admission in [Admission::Fifo, Admission::Fit, Admission::Affinity] {
                            config.policy = policy;
                            config.admission = admission;
                            let result = simulate(&rows, &config)?;
                            println!("{}", report::summary(&config, &result, seed, regime));
                        }
                    }
                }
            }
        }
        _ => unreachable!(),
    }
    Ok(())
}

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.is_empty() || args[0] == "--help" {
        println!("{HELP}");
        return;
    }
    if let Err(e) = parse(args).and_then(run) {
        eprintln!("kvsim: {e}");
        std::process::exit(2)
    }
}
