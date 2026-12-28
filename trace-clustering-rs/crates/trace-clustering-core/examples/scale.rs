//! A rough timing check at the size of a real log. `cargo run --release --example scale`.
use std::time::Instant;
use trace_clustering_core::profiles::Trace;
use trace_clustering_core::{build, finish, Options};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn main() {
    let mut rng = Rng(7);
    let activities = 24;
    let traces: Vec<Trace> = (0..13_087)
        .map(|case| {
            let len = 5 + rng.below(35);
            let activities: Vec<u32> = (0..len).map(|_| rng.below(activities) as u32).collect();
            Trace { case: case as i32, activities, resources: Vec::new(), start_ms: 0.0, end_ms: 1000.0 }
        })
        .collect();
    let names: Vec<String> = (0..activities).map(|i| format!("a{i}")).collect();
    let options = Options::default();

    let t0 = Instant::now();
    let model = build(&traces, &options);
    let built = t0.elapsed();
    let t1 = Instant::now();
    let result = finish(&model, &traces, &names, &[], &options);
    let cut = t1.elapsed();

    println!(
        "{} cases, {} profiles, {} clustered, {} dims -> {} clusters",
        result.stats.traces, result.stats.profiles, result.stats.clustered,
        result.stats.dimensions, result.stats.clusters
    );
    println!("build {built:?}, cut {cut:?}");
}
