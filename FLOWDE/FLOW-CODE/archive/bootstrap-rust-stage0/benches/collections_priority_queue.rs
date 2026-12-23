use std::collections::BinaryHeap;
use std::hint::black_box;
use std::io::Cursor;
use std::process::Command;
use std::time::{Duration, Instant};

use flowcode::checker::check;
use flowcode::parser::parse;
use flowcode::runtime::run_in;

const SOURCE: &str = r#"use collections
use io
@main
    0 -> set total
    loop 8
        collections.priority_queue_new -> collections.priority_queue_push 0 -> set queue
        1 -> set index
        loop 31
            queue -> collections.priority_queue_push index -> queue
            index + 1 -> index
        loop 8
            queue -> collections.priority_queue_remove_max -> queue
        0 -> set rank
        queue -> collections.priority_queue_values -> loop value
            rank + 1 -> weight
            value * weight -> contribution
            total + contribution -> total
            rank + 1 -> rank
    total -> io.show
"#;
const SAMPLES: usize = 7;
const ITERATIONS: usize = 1_000;

fn flowcode_workload(module: &flowcode::parser::Module, root: &std::path::Path) -> String {
    let mut output = Vec::new();
    run_in(module, Cursor::new([]), &mut output, root).expect("priority queue workload must run");
    String::from_utf8(output).expect("priority queue output must be UTF-8")
}

fn rust_workload() -> String {
    let mut total = 0i64;
    for _ in 0..8 {
        let mut queue = BinaryHeap::new();
        for value in 0..32 {
            queue.push(black_box(value));
        }
        for _ in 0..8 {
            queue.pop();
        }
        total += queue
            .into_sorted_vec()
            .into_iter()
            .rev()
            .enumerate()
            .map(|(rank, value)| value * (rank as i64 + 1))
            .sum::<i64>();
    }
    format!("{}\n", black_box(total))
}

fn main() {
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
    let module = parse(SOURCE).expect("priority queue benchmark must parse");
    check(&module).expect("priority queue benchmark must type-check");
    let flow_result = flowcode_workload(&module, &root);
    let rust_result = rust_workload();
    assert_eq!(
        flow_result, rust_result,
        "Rust and FlowCode workloads must produce identical output"
    );
    println!(
        "FlowCode priority queue benchmark | {} | {}-{} | samples={SAMPLES} | iterations/sample={ITERATIONS}",
        rustc_version.trim(),
        std::env::consts::ARCH,
        std::env::consts::OS
    );
    println!("validated output: {flow_result:?}");

    measure("FlowCode immutable max priority queue", || {
        black_box(flowcode_workload(black_box(&module), black_box(&root)));
    });
    measure("Rust BinaryHeap", || {
        black_box(rust_workload());
    });
}

fn measure(name: &str, mut operation: impl FnMut()) {
    operation();
    let mut samples = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let start = Instant::now();
        for _ in 0..ITERATIONS {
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
        median.as_secs_f64() * 1_000_000.0 / ITERATIONS as f64,
        mean.as_secs_f64() * 1_000_000.0 / ITERATIONS as f64
    );
}
