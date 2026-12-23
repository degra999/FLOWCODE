use std::hint::black_box;
use std::io::Cursor;
use std::process::Command;
use std::time::{Duration, Instant};

use flowcode::checker::check;
use flowcode::parser::{Module, parse};
use flowcode::runtime::run_in;

const SAMPLES: usize = 7;
const ITERATIONS: usize = 1_000;

struct Marker {
    name: &'static str,
    message: &'static str,
    module: Module,
}

fn flowcode_workload(marker: &Marker, root: &std::path::Path) -> (Result<(), String>, Vec<u8>) {
    let mut output = Vec::new();
    let result =
        run_in(&marker.module, Cursor::new([]), &mut output, root).map_err(|error| error.message);
    (result, output)
}

fn rust_workload(message: &str) -> (Result<(), String>, Vec<u8>) {
    (Err(black_box(message).to_owned()), Vec::new())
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
    let mut markers = Vec::new();
    for (name, message) in [
        ("todo", "not yet implemented"),
        ("unimplemented", "unimplemented code executed"),
        ("unreachable", "unreachable code executed"),
    ] {
        let source = format!("use debug\n@main\n    debug.{name}\n");
        let module = parse(&source).expect("debug marker benchmark must parse");
        check(&module).expect("debug marker benchmark must type-check");
        markers.push(Marker {
            name,
            message,
            module,
        });
    }
    println!(
        "FlowCode debug runtime markers | {} | {}-{} | failures/run=1 | samples={SAMPLES} | iterations/sample={ITERATIONS}",
        rustc_version.trim(),
        std::env::consts::ARCH,
        std::env::consts::OS
    );

    for marker in &markers {
        let flow_result = flowcode_workload(marker, &root);
        let rust_result = rust_workload(marker.message);
        assert_eq!(
            flow_result, rust_result,
            "failure result and output must match for {}",
            marker.name
        );
        println!("{} validated: {flow_result:?}", marker.name);
        measure(&format!("{} | FlowCode interpreter", marker.name), || {
            let _ = black_box(flowcode_workload(black_box(marker), black_box(&root)));
        });
        measure(&format!("{} | Rust native", marker.name), || {
            let _ = black_box(rust_workload(black_box(marker.message)));
        });
    }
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
