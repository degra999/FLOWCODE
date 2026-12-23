use std::hint::black_box;
use std::io::Cursor;
use std::process::Command;
use std::time::{Duration, Instant};

use flowcode::checker::check;
use flowcode::parser::parse;
use flowcode::runtime::run_in;

const SOURCE: &str = "use char\nuse io\n@main\n    0 -> set total\n    loop 128\n        \"é\" -> char.is_alphabetic\n            yes ->\n                total + 1 -> total\n        \"٧\" -> char.is_numeric\n            yes ->\n                total + 1 -> total\n        \"A\" -> char.is_uppercase\n            yes ->\n                total + 1 -> total\n        \"　\" -> char.is_whitespace\n            yes ->\n                total + 1 -> total\n        \"8\" -> char.digit_value | 0 -> digit\n        total + digit -> total\n    total -> io.show\n";
const SAMPLES: usize = 7;
const ITERATIONS: usize = 1_000;

fn rust_character_workload() -> String {
    let mut total = 0;
    for _ in 0..128 {
        if 'é'.is_alphabetic() {
            total += 1;
        }
        if '٧'.is_numeric() {
            total += 1;
        }
        if 'A'.is_uppercase() {
            total += 1;
        }
        if '　'.is_whitespace() {
            total += 1;
        }
        total += '8'.to_digit(10).unwrap_or(0) as i64;
    }
    format!("{total}\n")
}

fn flowcode_character_workload(
    module: &flowcode::parser::Module,
    root: &std::path::Path,
) -> String {
    let mut output = Vec::new();
    run_in(module, Cursor::new([]), &mut output, root).expect("character workload must run");
    String::from_utf8(output).expect("character output must be UTF-8")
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
        "FlowCode character stdlib | {} | {}-{} | operations/run=640 | samples={SAMPLES} | iterations/sample={ITERATIONS}",
        rustc_version.trim(),
        std::env::consts::ARCH,
        std::env::consts::OS
    );

    let module = parse(SOURCE).expect("character benchmark must parse");
    check(&module).expect("character benchmark must type-check");
    let flow_result = flowcode_character_workload(&module, &root);
    let rust_result = rust_character_workload();
    assert_eq!(
        flow_result, rust_result,
        "Rust and FlowCode workloads must produce identical output"
    );
    println!("validated output: {flow_result:?}");

    measure("FlowCode interpreter", || {
        black_box(flowcode_character_workload(
            black_box(&module),
            black_box(&root),
        ));
    });
    measure("Rust native", || {
        black_box(rust_character_workload());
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
