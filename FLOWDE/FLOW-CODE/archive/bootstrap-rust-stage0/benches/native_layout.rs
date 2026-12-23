use std::hint::black_box;
use std::time::{Duration, Instant};

const SAMPLES: usize = 7;
const SIZES: &[usize] = &[128, 16_384, 1_000_000];
const TARGET_ELEMENTS_PER_SAMPLE: usize = 10_000_000;

#[derive(Clone, Copy)]
struct Row {
    id: i64,
    value: i64,
}

fn main() {
    let iterations = match std::env::var("FLOW_NATIVE_BENCH_ITERATIONS") {
        Ok(value) => value.parse::<usize>().unwrap_or_else(|error| {
            eprintln!("invalid FLOW_NATIVE_BENCH_ITERATIONS: {error}");
            std::process::exit(2);
        }),
        Err(std::env::VarError::NotPresent) => 10,
        Err(error) => {
            eprintln!("cannot read FLOW_NATIVE_BENCH_ITERATIONS: {error}");
            std::process::exit(2);
        }
    };
    if iterations == 0 {
        eprintln!("FLOW_NATIVE_BENCH_ITERATIONS must be greater than zero");
        std::process::exit(2);
    }

    println!(
        "native layout baseline | FlowCode package {} | {}-{} | minimum iterations={} | samples={}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::ARCH,
        std::env::consts::OS,
        iterations,
        SAMPLES
    );

    for &size in SIZES {
        let rows: Vec<_> = (0..size)
            .map(|index| Row {
                id: index as i64,
                value: (index as i64) * 2,
            })
            .collect();
        let ids: Vec<_> = (0..size).map(|index| index as i64).collect();
        let values: Vec<_> = (0..size).map(|index| (index as i64) * 2).collect();
        let expected = 3 * (size as i64) * ((size as i64) - 1) / 2;
        let sample_iterations = iterations.max(TARGET_ELEMENTS_PER_SAMPLE.div_ceil(size));
        let aos_result = sum_aos(&rows);
        let soa_result = sum_soa(&ids, &values);
        assert_eq!(aos_result, expected, "AoS checksum mismatch at size {size}");
        assert_eq!(soa_result, expected, "SoA checksum mismatch at size {size}");
        assert_eq!(aos_result, soa_result, "layout checksums must match");

        println!("rows={size} | iterations={sample_iterations} | checksum={expected}");
        measure("native AoS", size, sample_iterations, || {
            black_box(sum_aos(black_box(&rows)));
        });
        measure("native SoA", size, sample_iterations, || {
            black_box(sum_soa(black_box(&ids), black_box(&values)));
        });
    }
}

fn sum_aos(rows: &[Row]) -> i64 {
    rows.iter().map(|row| row.id + row.value).sum()
}

fn sum_soa(ids: &[i64], values: &[i64]) -> i64 {
    ids.iter().zip(values).map(|(id, value)| id + value).sum()
}

fn measure(name: &str, size: usize, iterations: usize, mut operation: impl FnMut()) {
    operation();
    let mut samples = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let start = Instant::now();
        for _ in 0..iterations {
            operation();
        }
        samples.push(start.elapsed());
    }
    samples.sort_unstable();
    let median = samples[SAMPLES / 2];
    let average = samples
        .iter()
        .copied()
        .fold(Duration::ZERO, |total, sample| total + sample)
        / SAMPLES as u32;
    println!(
        "{name} ({size} rows): median {:>10.2} us/run | mean {:>10.2} us/run",
        median.as_secs_f64() * 1_000_000.0 / iterations as f64,
        average.as_secs_f64() * 1_000_000.0 / iterations as f64
    );
}
