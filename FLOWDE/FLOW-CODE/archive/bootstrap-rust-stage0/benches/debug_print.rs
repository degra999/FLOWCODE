use std::hint::black_box;
use std::io::Cursor;
use std::process::Command;
use std::time::{Duration, Instant};

use flowcode::checker::check;
use flowcode::parser::parse;
use flowcode::runtime::run_in_with_process_and_args_and_stderr;

const VALUES: usize = 128;
const SAMPLES: usize = 7;
const ITERATIONS: usize = 1_000;

fn source() -> String {
    let statements = (0..VALUES)
        .map(|value| format!("    {value} -> debug.print\n"))
        .collect::<String>();
    format!("use debug\n@main\n{statements}")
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
    .expect("debug.print workload must complete successfully");
    assert!(stdout.is_empty(), "debug output must not reach stdout");
    stderr
}

fn rust_workload() -> Vec<u8> {
    let mut stderr = Vec::new();
    for value in 0..VALUES {
        use std::io::Write;
        writeln!(
            &mut stderr,
            "<source:0>:{}:5: {}",
            value + 3,
            black_box(value)
        )
        .expect("writing to Vec must succeed");
    }
    stderr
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
    let module = parse(&source()).expect("debug.print benchmark must parse");
    check(&module).expect("debug.print benchmark must type-check");
    let flow_output = flowcode_workload(&module, &root);
    let rust_output = rust_workload();
    assert_eq!(
        flow_output, rust_output,
        "FlowCode and Rust debug output must match"
    );
    println!(
        "FlowCode debug.print | {} | {}-{} | values/run={VALUES} | samples={SAMPLES} | iterations/sample={ITERATIONS}",
        rustc_version.trim(),
        std::env::consts::ARCH,
        std::env::consts::OS
    );
    println!("validated stderr bytes: {}", flow_output.len());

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
