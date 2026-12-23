use std::fmt::{self, Display, Write as _};
use std::hint::black_box;
use std::io::Cursor;
use std::process::Command;
use std::time::{Duration, Instant};

use flowcode::checker::check;
use flowcode::parser::parse;
use flowcode::runtime::run_in;

const SOURCE: &str = "use io\n#Task\n    title:string\n    score:int\n@main\n    loop 128\n        Task \"task\\nline\" 12 -> task\n        task -> io.show\n";
const SAMPLES: usize = 7;
const ITERATIONS: usize = 1_000;

struct Task {
    title: &'static str,
    score: i64,
}

impl Display for Task {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "Task {{ title: {}, score: {} }}",
            self.title, self.score
        )
    }
}

fn rust_display_workload() -> String {
    let mut output = String::new();
    for _ in 0..128 {
        let task = Task {
            title: "task\nline",
            score: 12,
        };
        writeln!(&mut output, "{task}").expect("writing to String cannot fail");
    }
    black_box(output)
}

fn flowcode_display_workload(module: &flowcode::parser::Module, root: &std::path::Path) -> String {
    let mut output = Vec::new();
    run_in(module, Cursor::new([]), &mut output, root).expect("display workload must run");
    String::from_utf8(output).expect("display output must be UTF-8")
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
        "FlowCode human-readable struct display | {} | {}-{} | values/run=128 | samples={SAMPLES} | iterations/sample={ITERATIONS}",
        rustc_version.trim(),
        std::env::consts::ARCH,
        std::env::consts::OS
    );

    let module = parse(SOURCE).expect("display benchmark must parse");
    check(&module).expect("display benchmark must type-check");
    let flow_result = flowcode_display_workload(&module, &root);
    let rust_result = rust_display_workload();
    assert_eq!(
        flow_result, rust_result,
        "Rust and FlowCode human-readable representations must match"
    );
    println!("validated output bytes: {}", flow_result.len());

    measure("FlowCode interpreter", || {
        black_box(flowcode_display_workload(
            black_box(&module),
            black_box(&root),
        ));
    });
    measure("Rust native", || {
        black_box(rust_display_workload());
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
