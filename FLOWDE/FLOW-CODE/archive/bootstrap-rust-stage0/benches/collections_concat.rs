use std::hint::black_box;
use std::io::Cursor;
use std::process::Command;
use std::time::{Duration, Instant};

use flowcode::checker::check;
use flowcode::parser::parse;
use flowcode::runtime::run_in;

const VALUES_PER_LIST: usize = 64;
const SAMPLES: usize = 7;
const ITERATIONS: usize = 1_000;

fn source() -> String {
    let left = (0..VALUES_PER_LIST)
        .map(|value| value.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let right = (VALUES_PER_LIST..2 * VALUES_PER_LIST)
        .map(|value| value.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "use collections\nuse io\n@main\n    [{left}] -> left\n    [{right}] -> right\n    left -> collections.extend right -> joined\n    joined -> io.show\n"
    )
}

fn flowcode_workload(module: &flowcode::parser::Module, root: &std::path::Path) -> String {
    let mut output = Vec::new();
    run_in(module, Cursor::new([]), &mut output, root).expect("concatenation workload must run");
    String::from_utf8(output).expect("concatenation output must be UTF-8")
}

fn rust_workload() -> String {
    let left = (0..VALUES_PER_LIST as i64)
        .map(black_box)
        .collect::<Vec<_>>();
    let right = (VALUES_PER_LIST as i64..(2 * VALUES_PER_LIST) as i64)
        .map(black_box)
        .collect::<Vec<_>>();
    let joined = left.into_iter().chain(right).collect::<Vec<_>>();
    format!("{:?}\n", black_box(joined))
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
    let module = parse(&source()).expect("concatenation benchmark must parse");
    check(&module).expect("concatenation benchmark must type-check");
    let flow_result = flowcode_workload(&module, &root);
    let rust_result = rust_workload();
    assert_eq!(
        flow_result, rust_result,
        "Rust and FlowCode concatenation outputs must match"
    );
    println!(
        "FlowCode list concatenation | {} | {}-{} | lists/run=2 | values/list={VALUES_PER_LIST} | samples={SAMPLES} | iterations/sample={ITERATIONS}",
        rustc_version.trim(),
        std::env::consts::ARCH,
        std::env::consts::OS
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
