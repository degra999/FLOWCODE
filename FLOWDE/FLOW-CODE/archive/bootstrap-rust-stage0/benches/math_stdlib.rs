use std::hint::black_box;
use std::io::Cursor;
use std::process::Command;
use std::time::{Duration, Instant};

use flowcode::checker::check;
use flowcode::parser::parse;
use flowcode::runtime::run_in;

const SOURCE: &str = "use io\nuse math\n@main\n    0.0 -> set total\n    loop 128\n        0.5 -> math.pow 3.0 -> powered\n        4.0 -> math.sqrt -> root\n        0.0 -> math.sin -> sine\n        total + powered + root + sine -> total\n    total -> io.show\n";
const SAMPLES: usize = 7;
const ITERATIONS: usize = 1_000;

fn rust_math_workload() -> String {
    let mut total = 0.0;
    for _ in 0..128 {
        let powered = 0.5f64.powf(3.0);
        let root = 4.0f64.sqrt();
        let sine = 0.0f64.sin();
        total = total + powered + root + sine;
    }
    format!("{total}\n")
}

fn flowcode_math_workload(module: &flowcode::parser::Module, root: &std::path::Path) -> String {
    let mut output = Vec::new();
    run_in(module, Cursor::new([]), &mut output, root).expect("math workload must run");
    String::from_utf8(output).expect("math output must be UTF-8")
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
        "FlowCode math stdlib | {} | {}-{} | operations/run=384 | samples={SAMPLES} | iterations/sample={ITERATIONS}",
        rustc_version.trim(),
        std::env::consts::ARCH,
        std::env::consts::OS
    );

    let module = parse(SOURCE).expect("math benchmark must parse");
    check(&module).expect("math benchmark must type-check");
    let flow_result = flowcode_math_workload(&module, &root);
    let rust_result = rust_math_workload();
    assert_eq!(
        flow_result, rust_result,
        "Rust and FlowCode workloads must produce identical output"
    );
    println!("validated output: {flow_result:?}");

    measure("FlowCode interpreter", || {
        black_box(flowcode_math_workload(black_box(&module), black_box(&root)));
    });
    measure("Rust native", || {
        black_box(rust_math_workload());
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
