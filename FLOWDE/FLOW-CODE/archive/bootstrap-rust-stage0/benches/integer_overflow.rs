use std::hint::black_box;
use std::io::Cursor;
use std::process::Command;
use std::time::{Duration, Instant};

use flowcode::checker::check;
use flowcode::parser::parse;
use flowcode::runtime::run_in;

const SOURCE: &str = "use io\nuse math\n@main\n    9223372036854775807 -> maximum\n    0 - 9223372036854775807 - 1 -> minimum\n    0 -> set total\n    loop 128\n        maximum -> math.checked_add 1 | 0 -> checked\n        maximum -> math.saturating_add 1 -> saturated\n        maximum -> math.wrapping_add 1 -> wrapped\n        total + checked -> total\n        saturated == maximum\n            yes ->\n                total + 1 -> total\n            no ->\n                total + 0 -> total\n        wrapped == minimum\n            yes ->\n                total + 1 -> total\n            no ->\n                total + 0 -> total\n    total -> io.show\n";
const SAMPLES: usize = 7;
const ITERATIONS: usize = 1_000;

fn rust_integer_workload() -> String {
    let maximum = black_box(i64::MAX);
    let minimum = black_box(i64::MIN);
    let one = black_box(1i64);
    let mut total = 0i64;
    for _ in 0..128 {
        let checked = black_box(maximum.checked_add(one)).unwrap_or(0);
        let saturated = black_box(maximum.saturating_add(one));
        let wrapped = black_box(maximum.wrapping_add(one));
        total += checked;
        if saturated == maximum {
            total += 1;
        }
        if wrapped == minimum {
            total += 1;
        }
    }
    format!("{}\n", black_box(total))
}

fn flowcode_integer_workload(module: &flowcode::parser::Module, root: &std::path::Path) -> String {
    let mut output = Vec::new();
    run_in(module, Cursor::new([]), &mut output, root).expect("integer overflow workload must run");
    String::from_utf8(output).expect("integer overflow output must be UTF-8")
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
        "FlowCode integer overflow policies | {} | {}-{} | operations/run=384 | samples={SAMPLES} | iterations/sample={ITERATIONS}",
        rustc_version.trim(),
        std::env::consts::ARCH,
        std::env::consts::OS
    );

    let module = parse(SOURCE).expect("integer overflow benchmark must parse");
    check(&module).expect("integer overflow benchmark must type-check");
    let flow_result = flowcode_integer_workload(&module, &root);
    let rust_result = rust_integer_workload();
    assert_eq!(
        flow_result, rust_result,
        "Rust and FlowCode workloads must produce identical output"
    );
    println!("validated output: {flow_result:?}");

    measure("FlowCode interpreter", || {
        black_box(flowcode_integer_workload(
            black_box(&module),
            black_box(&root),
        ));
    });
    measure("Rust native", || {
        black_box(rust_integer_workload());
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
