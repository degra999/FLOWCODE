use std::hint::black_box;
use std::io::Cursor;
use std::process::Command;
use std::time::{Duration, Instant};

use flowcode::checker::check;
use flowcode::parser::parse;
use flowcode::runtime::run_in;

const SOURCE: &str = include_str!("../examples/phase1/11-task-summary.flow");
const SAMPLES: usize = 7;
const DEFAULT_ITERATIONS: usize = 1_000;
const TARGET_ROWS_PER_SAMPLE: usize = 20_000;
const SIZES: &[usize] = &[2, 128];

#[derive(Clone, Copy)]
struct Task {
    score: i64,
}

fn rust_task_summary(scores: &[i64]) -> String {
    let mut tasks = Vec::with_capacity(scores.len());
    for &score in scores {
        tasks.push(Task { score });
    }
    let total: i64 = tasks.iter().map(|task| task.score).sum();
    let status = if total >= scores.iter().sum() {
        "target met"
    } else {
        "target not met"
    };
    let values: Vec<&str> = Vec::new();
    let missing = values.first().copied().unwrap_or("missing");
    format!("{total}\n{status}\n{missing}\n")
}

fn flowcode_task_summary(module: &flowcode::parser::Module, root: &std::path::Path) -> String {
    let mut output = Vec::new();
    run_in(module, Cursor::new([]), &mut output, root).expect("FlowCode workload must run");
    String::from_utf8(output).expect("FlowCode output must be UTF-8")
}

fn main() {
    let minimum_iterations = std::env::var("FLOW_APP_BENCH_ITERATIONS")
        .map(|value| {
            value.parse::<usize>().unwrap_or_else(|error| {
                eprintln!("invalid FLOW_APP_BENCH_ITERATIONS: {error}");
                std::process::exit(2);
            })
        })
        .unwrap_or(DEFAULT_ITERATIONS);
    if minimum_iterations == 0 {
        eprintln!("FLOW_APP_BENCH_ITERATIONS must be greater than zero");
        std::process::exit(2);
    }

    let root = std::env::current_dir()
        .expect("benchmark working directory must be available")
        .canonicalize()
        .expect("benchmark working directory must resolve");
    let rustc_version = Command::new("rustc")
        .arg("--version")
        .output()
        .expect("rustc --version must succeed");
    assert!(
        rustc_version.status.success(),
        "rustc --version returned a failure status"
    );
    let rustc_version =
        String::from_utf8(rustc_version.stdout).expect("rustc version must be UTF-8");
    println!(
        "phase 1 app | {} | {}-{} | samples={} | target_rows_per_sample={}",
        rustc_version.trim(),
        std::env::consts::ARCH,
        std::env::consts::OS,
        SAMPLES,
        TARGET_ROWS_PER_SAMPLE
    );
    for &rows in SIZES {
        let scores: Vec<_> = if rows == 2 { vec![8, 6] } else { vec![1; rows] };
        let total: i64 = scores.iter().sum();
        let tasks = scores
            .iter()
            .map(|score| format!("Task {score}"))
            .collect::<Vec<_>>()
            .join(", ");
        let source = SOURCE
            .replace("[Task 8, Task 6]", &format!("[{tasks}]"))
            .replace("total >= 14", &format!("total >= {total}"));
        let module = parse(&source).expect("benchmark example must parse");
        check(&module).expect("benchmark example must type-check");
        let flow_result = flowcode_task_summary(&module, &root);
        let rust_result = rust_task_summary(&scores);
        assert_eq!(
            flow_result, rust_result,
            "Rust and FlowCode workloads must produce identical output at {rows} rows"
        );
        let iterations = minimum_iterations.max(TARGET_ROWS_PER_SAMPLE / rows);
        println!(
            "rows={rows} | iterations={iterations} | output={:?}",
            flow_result
        );
        measure("FlowCode interpreter", iterations, || {
            black_box(flowcode_task_summary(black_box(&module), black_box(&root)));
        });
        measure("Rust native", iterations, || {
            black_box(rust_task_summary(black_box(&scores)));
        });
    }
}

fn measure(name: &str, iterations: usize, mut operation: impl FnMut()) {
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
    let mean = samples
        .iter()
        .copied()
        .fold(Duration::ZERO, |total, sample| total + sample)
        / SAMPLES as u32;
    println!(
        "{name}: median {:>10.2} us/run | mean {:>10.2} us/run",
        median.as_secs_f64() * 1_000_000.0 / iterations as f64,
        mean.as_secs_f64() * 1_000_000.0 / iterations as f64
    );
}
