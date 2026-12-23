use std::hint::black_box;
use std::io::Cursor;
use std::process::Command;
use std::time::{Duration, Instant};

use flowcode::checker::check;
use flowcode::parser::parse;
use flowcode::runtime::run_in;

const SOURCE: &str = "use collections\nuse io\n@main\n    0 -> set total\n    loop 128\n        8 -> collections.list_with_capacity | [0] -> collections.add 3 -> with_three\n        with_three -> collections.add 1 -> with_one\n        with_one -> collections.add 1 -> with_duplicate\n        with_duplicate -> collections.insert 1 2 | [0] -> inserted\n        inserted -> collections.swap_remove 2 | [0] -> swapped\n        swapped -> collections.extend [2, 0] -> extended\n        extended -> collections.reverse -> reversed\n        reversed -> collections.sort -> sorted\n        sorted -> collections.dedup -> unique\n        unique -> collections.contains 2 -> found\n        found\n            yes ->\n                total + 1 -> total\n            no ->\n                total + 0 -> total\n        unique -> collections.last | 0 -> last\n        total + last -> total\n        unique -> collections.count -> count\n        total + count -> total\n    total -> io.show\n";
const SAMPLES: usize = 7;
const ITERATIONS: usize = 1_000;

fn rust_list_workload() -> String {
    let mut total = 0i64;
    for _ in 0..128 {
        let mut values = Vec::with_capacity(8);
        values.push(3);
        let mut next = values.clone();
        next.push(1);
        values = next;
        let mut next = values.clone();
        next.push(1);
        values = next;
        let mut next = values.clone();
        next.insert(1, 2);
        values = next;
        let mut next = values.clone();
        next.swap_remove(2);
        values = next;
        let mut next = values.clone();
        next.extend([2, 0]);
        values = next;
        let mut next = values.clone();
        next.reverse();
        values = next;
        values.sort();
        values.dedup();
        total += i64::from(values.contains(&2));
        total += values.last().copied().unwrap_or(0);
        total += values.len() as i64;
    }
    format!("{}\n", black_box(total))
}

fn flowcode_list_workload(module: &flowcode::parser::Module, root: &std::path::Path) -> String {
    let mut output = Vec::new();
    run_in(module, Cursor::new([]), &mut output, root).expect("list workload must run");
    String::from_utf8(output).expect("list output must be UTF-8")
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
    println!(
        "FlowCode list stdlib | {} | {}-{} | operations/run=1,664 | samples={SAMPLES} | iterations/sample={ITERATIONS}",
        rustc_version.trim(),
        std::env::consts::ARCH,
        std::env::consts::OS
    );

    let module = parse(SOURCE).expect("list benchmark must parse");
    check(&module).expect("list benchmark must type-check");
    let flow_result = flowcode_list_workload(&module, &root);
    let rust_result = rust_list_workload();
    assert_eq!(
        flow_result, rust_result,
        "Rust and FlowCode workloads must produce identical output"
    );
    println!("validated output: {flow_result:?}");

    measure("FlowCode interpreter", || {
        black_box(flowcode_list_workload(black_box(&module), black_box(&root)));
    });
    measure("Rust native", || {
        black_box(rust_list_workload());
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
