use std::hint::black_box;
use std::io::{Cursor, Write};
use std::process::Command;
use std::time::{Duration, Instant};

use flowcode::checker::check;
use flowcode::parser::parse;
use flowcode::runtime::run_in_with_process_and_args_and_stderr;

const WRITES_PER_RUN: usize = 128;
const TEXT: &str = "flowcode-diagnostic";
const SAMPLES: usize = 7;
const ITERATIONS: usize = 1_000;

fn source() -> String {
    let writes = (0..WRITES_PER_RUN)
        .map(|_| format!("    \"{TEXT}\" -> io.show_error\n"))
        .collect::<String>();
    format!("use io\n@main\n{writes}")
}

fn flowcode_workload(module: &flowcode::parser::Module, root: &std::path::Path) -> Vec<u8> {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    run_in_with_process_and_args_and_stderr(
        module,
        Cursor::new([]),
        &mut stdout,
        &mut stderr,
        root,
        false,
        Vec::new(),
    )
    .expect("io.show_error workload must run");
    assert!(stdout.is_empty(), "error output must not leak to stdout");
    stderr
}

fn rust_workload() -> Vec<u8> {
    let mut output = Vec::with_capacity(WRITES_PER_RUN * (TEXT.len() + 1));
    for _ in 0..WRITES_PER_RUN {
        output.write_all(black_box(TEXT.as_bytes())).unwrap();
        output.write_all(b"\n").unwrap();
    }
    black_box(output)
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
    let module = parse(&source()).expect("io.show_error benchmark must parse");
    check(&module).expect("io.show_error benchmark must type-check");
    let flow_result = flowcode_workload(&module, &root);
    let rust_result = rust_workload();
    assert_eq!(flow_result, rust_result, "stderr bytes must match exactly");
    println!(
        "FlowCode io.show_error | {} | {}-{} | writes/run={WRITES_PER_RUN} | bytes/write={} | samples={SAMPLES} | iterations/sample={ITERATIONS}",
        rustc_version.trim(),
        std::env::consts::ARCH,
        std::env::consts::OS,
        TEXT.len() + 1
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
