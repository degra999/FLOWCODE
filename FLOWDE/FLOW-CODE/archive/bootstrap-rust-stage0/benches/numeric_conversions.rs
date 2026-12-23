use std::hint::black_box;
use std::io::{Cursor, Write};
use std::process::Command;
use std::time::{Duration, Instant};

use flowcode::checker::check;
use flowcode::parser::parse;
use flowcode::runtime::run_in;

const SAMPLES: usize = 7;
const ITERATIONS: usize = 1_000;

fn flowcode_workload(module: &flowcode::parser::Module, root: &std::path::Path) -> Vec<u8> {
    let mut output = Vec::new();
    run_in(module, Cursor::new([]), &mut output, root)
        .expect("numeric-conversion workload must complete successfully");
    output
}

fn rust_workload() -> Vec<u8> {
    let mut output = Vec::with_capacity(128 * 3);
    for _ in 0..128 {
        writeln!(output, "{}", black_box(12.75_f64).trunc() as i64)
            .expect("writing to a Vec must succeed");
    }
    output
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
    let source = "use convert\nuse io\n@main\n    loop 128\n        12.75 -> convert.float_to_int | 0 -> io.show\n";
    let module = parse(source).expect("numeric-conversion benchmark must parse");
    check(&module).expect("numeric-conversion benchmark must type-check");
    let flow_output = flowcode_workload(&module, &root);
    let rust_output = rust_workload();
    assert_eq!(
        flow_output, rust_output,
        "FlowCode and Rust numeric-conversion outputs must match"
    );
    println!(
        "FlowCode float-to-int conversions | {} | {}-{} | conversions/run=128 | samples={SAMPLES} | iterations/sample={ITERATIONS}",
        rustc_version.trim(),
        std::env::consts::ARCH,
        std::env::consts::OS
    );
    println!("validated output bytes: {}", flow_output.len());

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
