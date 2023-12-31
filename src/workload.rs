//! Reproducible, trace-driven workloads. No platform-specific random dependency.
use crate::cache::Request;
use std::io::BufRead;

pub const HEADER: &str = "id,arrival,family,shared,prompt,output";

pub fn read(reader: impl BufRead) -> Result<Vec<Request>, String> {
    let mut requests = Vec::new();
    for (i, line) in reader.lines().enumerate() {
        let line = line.map_err(|e| e.to_string())?;
        if i == 0 && line == HEADER {
            continue;
        }
        let values = line
            .split(',')
            .map(|x| x.trim().parse::<u64>())
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| format!("line {} expects unsigned integers", i + 1))?;
        if values.len() != 6 {
            return Err(format!("line {} expects six fields", i + 1));
        }
        requests.push(Request {
            id: values[0],
            arrival: values[1],
            family: values[2],
            shared: values[3],
            prompt: values[4],
            output: values[5],
        });
        if requests.len() > 100_000 {
            return Err("trace exceeds 100,000 requests".into());
        }
    }
    Ok(requests)
}

struct Stream(u64);
impl Stream {
    fn next(&mut self, limit: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 32) * limit) >> 32
    }
}

// Families have stable prompt templates. A rotating hot set changes popularity
// without changing the token histories represented by the family IDs.
pub fn generate(seed: u64, count: usize, regime: &str) -> Result<Vec<Request>, String> {
    if count == 0 || count > 100_000 {
        return Err("count must be in [1,100000]".into());
    }
    let mut stream = Stream(seed);
    let mut rows = Vec::new();
    let mut time = 0u64;
    for i in 0..count {
        let hot = stream.next(100) < 76;
        let common = stream.next(3);
        let rare = 3 + stream.next(17);
        let ordinary = if hot { common } else { rare };
        let family = match regime {
            "stationary" => ordinary,
            "shift" if i >= count / 2 => (ordinary + 10) % 20,
            "shift" => ordinary,
            "unique" => i as u64,
            _ => return Err(format!("unknown regime {regime}")),
        };
        if i > 0 {
            // Short bursts followed by idle gaps make evictable pages observable.
            time += if i % 12 == 0 {
                34 + stream.next(20)
            } else {
                stream.next(3)
            };
        }
        let shared = 64;
        let prompt = shared + 1 + stream.next(64);
        let output = if stream.next(10) == 0 {
            72 + stream.next(40)
        } else {
            8 + stream.next(32)
        };
        rows.push(Request {
            id: i as u64,
            arrival: time,
            family,
            shared,
            prompt,
            output,
        });
    }
    Ok(rows)
}
