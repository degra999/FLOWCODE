use std::hint::black_box;
use std::io::Cursor;
use std::process::Command;
use std::time::{Duration, Instant};

use flowcode::checker::check;
use flowcode::parser::parse;
use flowcode::runtime::run_in;

const MESSAGE: &str = "requested failure";
const SAMPLES: usize = 7;
const ITERATIONS: usize = 1_000;

fn flowcode_workload(
    module: &flowcode::parser::Module,
    root: &std::path::Path,
) -> (Result<(), String>, Vec<u8>) {
    let mut output = Vec::new();
    (
        run_in(module, Cursor::new([]), &mut output, root).map_err(|error| error.message),
        output,
    )
}

fn rust_workload() -> (Result<(), String>, Vec<u8>) {
    let message = black_box(MESSAGE);
    (Err(message.to_owned()), Vec::new())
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
    let source = format!("use debug\n@main\n    \"{MESSAGE}\" -> debug.fail\n");
    let module = parse(&source).expect("debug.fail benchmark must parse");
    check(&module).expect("debug.fail benchmark must type-check");
    let flow_result = flowcode_workload(&module, &root);
    let rust_result = rust_workload();
    assert_eq!(
        flow_result, rust_result,
        "failure result and output must match"
    );
    println!(
        "FlowCode debug.fail | {} | {}-{} | failures/run=1 | samples={SAMPLES} | iterations/sample={ITERATIONS}",
        rustc_version.trim(),
        std::env::consts::ARCH,
        std::env::consts::OS
    );
    println!("validated failure result and output: {flow_result:?}");

    measure("FlowCode interpreter", || {
        let _ = black_box(flowcode_workload(black_box(&module), black_box(&root)));
    });
    measure("Rust native", || {
        let _ = black_box(rust_workload());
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
