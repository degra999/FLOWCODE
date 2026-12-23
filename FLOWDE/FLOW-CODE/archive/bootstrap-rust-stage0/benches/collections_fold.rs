use std::hint::black_box;
use std::io::{Cursor, Write};
use std::process::Command;
use std::time::{Duration, Instant};

use flowcode::checker::check;
use flowcode::parser::parse;
use flowcode::runtime::run_in;

const ITEMS: usize = 128;
const SAMPLES: usize = 7;
const ITERATIONS: usize = 1_000;

fn source() -> String {
    let values = (0..ITEMS)
        .map(|value| value.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "use io\n@add total:int value:int\n    total + value -> back\n@main\n    [{values}] | fold call add 0 -> total\n    total -> io.show\n"
    )
}

fn flowcode_workload(module: &flowcode::parser::Module, root: &std::path::Path) -> Vec<u8> {
    let mut output = Vec::new();
    run_in(module, Cursor::new([]), &mut output, root)
        .expect("fold workload must complete successfully");
    output
}

fn rust_workload() -> Vec<u8> {
    let values = (0..ITEMS).map(|value| value as i64).collect::<Vec<_>>();
    let total = black_box(values)
        .into_iter()
        .fold(0_i64, |total, value| total + black_box(value));
    let mut output = Vec::new();
    writeln!(&mut output, "{total}").expect("writing to Vec must succeed");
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
    let module = parse(&source()).expect("fold benchmark must parse");
    check(&module).expect("fold benchmark must type-check");
    let flow_output = flowcode_workload(&module, &root);
    let rust_output = rust_workload();
    assert_eq!(
        flow_output, rust_output,
        "FlowCode and Rust fold outputs must match"
    );
    println!(
        "FlowCode list fold | {} | {}-{} | elements/run={ITEMS} | samples={SAMPLES} | iterations/sample={ITERATIONS}",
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
