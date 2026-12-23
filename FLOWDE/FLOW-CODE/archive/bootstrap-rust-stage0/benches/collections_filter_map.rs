use std::hint::black_box;
use std::io::Cursor;
use std::process::Command;
use std::time::{Duration, Instant};

use flowcode::checker::check;
use flowcode::parser::parse;
use flowcode::runtime::run_in;

const VALUES: usize = 128;
const SAMPLES: usize = 7;
const ITERATIONS: usize = 1_000;

fn source() -> String {
    let values = (0..VALUES)
        .map(|value| value.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let allowed = (0..VALUES)
        .step_by(2)
        .map(|value| value.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "use collections\nuse io\n@lookup value:int allowed:list<int>\n    allowed -> collections.find value -> back\n@main\n    [{allowed}] -> allowed\n    [{values}] | filter_map call lookup allowed -> selected\n    selected -> io.show\n"
    )
}

fn flowcode_workload(module: &flowcode::parser::Module, root: &std::path::Path) -> String {
    let mut output = Vec::new();
    run_in(module, Cursor::new([]), &mut output, root).expect("filter_map workload must run");
    String::from_utf8(output).expect("filter_map output must be UTF-8")
}

fn rust_workload() -> String {
    let allowed = (0..VALUES as i64)
        .step_by(2)
        .map(black_box)
        .collect::<Vec<_>>();
    let values = (0..VALUES as i64).map(black_box).collect::<Vec<_>>();
    let selected = values
        .into_iter()
        .filter_map(|value| {
            allowed
                .iter()
                .copied()
                .find(|candidate| *candidate == value)
        })
        .collect::<Vec<_>>();
    format!("{:?}\n", black_box(selected))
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
    let module = parse(&source()).expect("filter_map benchmark must parse");
    check(&module).expect("filter_map benchmark must type-check");
    let flow_result = flowcode_workload(&module, &root);
    let rust_result = rust_workload();
    assert_eq!(
        flow_result, rust_result,
        "Rust and FlowCode filter_map outputs must match"
    );
    println!(
        "FlowCode list filter_map | {} | {}-{} | values/run={VALUES} | matches/run={} | samples={SAMPLES} | iterations/sample={ITERATIONS}",
        rustc_version.trim(),
        std::env::consts::ARCH,
        std::env::consts::OS,
        VALUES / 2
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
