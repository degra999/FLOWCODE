use std::hint::black_box;
use std::io::Cursor;
use std::process::Command;
use std::time::{Duration, Instant};

use flowcode::checker::check;
use flowcode::parser::parse;
use flowcode::runtime::run_in;

const SOURCE: &str = "use collections\nuse debug\nuse io\n@main\n    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31] -> values\n    values -> collections.chunks 8 -> debug.format -> io.show\n    values -> collections.windows 8 -> debug.format -> io.show\n    values -> collections.split_at 16 -> debug.format -> io.show\n    values -> collections.binary_search 23 -> debug.format -> io.show\n    values -> collections.copy -> debug.format -> io.show\n    values -> collections.fill 0 -> debug.format -> io.show\n";
const SAMPLES: usize = 7;
const ITERATIONS: usize = 1_000;

fn rust_workload() -> String {
    let values: Vec<i64> = (0..32).collect();
    let chunks: Vec<_> = values.chunks(8).collect();
    let windows: Vec<_> = values.windows(8).collect();
    let index = values.binary_search(&23).ok();
    let copied = values.clone();
    let filled = vec![0; values.len()];
    format!(
        "Ok({chunks:?})\nOk({windows:?})\nOk([{:?}, {:?}])\nSome({})\n{copied:?}\n{filled:?}\n",
        &values[..16],
        &values[16..],
        index.expect("search value must exist")
    )
}

fn flowcode_workload(module: &flowcode::parser::Module, root: &std::path::Path) -> String {
    let mut output = Vec::new();
    run_in(module, Cursor::new([]), &mut output, root).expect("slice workload must run");
    String::from_utf8(output).expect("slice output must be UTF-8")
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
        "FlowCode immutable list algorithms | {} | {}-{} | list-size=32 | operations/run=6 | samples={SAMPLES} | iterations/sample={ITERATIONS}",
        rustc_version.trim(),
        std::env::consts::ARCH,
        std::env::consts::OS
    );

    let module = parse(SOURCE).expect("list algorithm benchmark must parse");
    check(&module).expect("list algorithm benchmark must type-check");
    let flow_result = flowcode_workload(&module, &root);
    let rust_result = rust_workload();
    assert_eq!(
        flow_result, rust_result,
        "Rust and FlowCode workloads must produce identical output"
    );
    println!("validated output bytes: {}", flow_result.len());

    measure("FlowCode interpreter", || {
        black_box(flowcode_workload(black_box(&module), black_box(&root)));
    });
    measure("Rust native", || {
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
