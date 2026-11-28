use std::{hint::black_box, time::Instant};
use xonar_discovery::{Mock, capture};

fn main() {
    let fixture = Mock::example().unwrap();
    let start = Instant::now();
    let iterations = 2_000;
    for _ in 0..iterations {
        black_box(capture(black_box(&fixture), "mock"));
    }
    let elapsed = start.elapsed();
    println!(
        "mock report, {iterations} iterations: {:.1} µs/report",
        elapsed.as_secs_f64() * 1e6 / f64::from(iterations)
    );
}
