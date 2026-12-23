use std::collections::BTreeSet;
use std::fmt::Debug;
use std::hint::black_box;
use std::io::Cursor;
use std::process::Command;
use std::time::{Duration, Instant};

use flowcode::checker::check;
use flowcode::parser::{Module, parse};
use flowcode::runtime::run_in;

const VALUES: usize = 128;
const SAMPLES: usize = 7;
const ITERATIONS: usize = 1_000;

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Task {
    rank: i64,
    label: String,
}

fn source() -> String {
    let declarations = (0..VALUES)
        .rev()
        .map(|rank| format!("    Task {rank} \"task-{rank:03}\" -> task{rank}\n"))
        .collect::<Vec<_>>()
        .join("");
    let values = (0..VALUES)
        .rev()
        .map(|rank| format!("task{rank}"))
        .collect::<Vec<_>>()
        .join(", ");
    let set_adds = (0..VALUES)
        .rev()
        .chain((0..VALUES).rev())
        .map(|rank| format!(" -> collections.set_add task{rank}"))
        .collect::<Vec<_>>()
        .join("");
    format!(
        "use collections\nuse debug\nuse io\n#Task\n    rank:int\n    label:string\n@main\n{declarations}    [{values}] -> collections.sort -> debug.format -> io.show\n    collections.set_new{set_adds} -> collections.set_values -> debug.format -> io.show\n"
    )
}

fn rust_ordering_workload() -> String {
    let mut tasks: Vec<_> = (0..VALUES)
        .rev()
        .map(|rank| Task {
            rank: rank as i64,
            label: format!("task-{rank:03}"),
        })
        .collect();
    tasks.sort();
    let mut output = format!("{tasks:?}\n");
    let mut set = BTreeSet::new();
    for rank in (0..VALUES).rev().chain((0..VALUES).rev()) {
        set.insert(Task {
            rank: rank as i64,
            label: format!("task-{rank:03}"),
        });
    }
    let set_values: Vec<_> = set.into_iter().collect();
    output.push_str(&format!("{set_values:?}\n"));
    black_box(output)
}

fn flowcode_ordering_workload(module: &Module, root: &std::path::Path) -> String {
    let mut output = Vec::new();
    run_in(module, Cursor::new([]), &mut output, root).expect("ordering workload must run");
    String::from_utf8(output).expect("ordering output must be UTF-8")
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
        "FlowCode structural sort and Set | {} | {}-{} | values/run={VALUES} | set additions/run={} | samples={SAMPLES} | iterations/sample={ITERATIONS}",
        rustc_version.trim(),
        std::env::consts::ARCH,
        std::env::consts::OS,
        2 * VALUES
    );

    let module = parse(&source()).expect("struct ordering benchmark must parse");
    check(&module).expect("struct ordering benchmark must type-check");
    let flow_result = flowcode_ordering_workload(&module, &root);
    let rust_result = rust_ordering_workload();
    assert_eq!(
        flow_result, rust_result,
        "Rust and FlowCode sorted output must match"
    );
    println!("validated output bytes: {}", flow_result.len());

    measure("FlowCode interpreter", || {
        black_box(flowcode_ordering_workload(
            black_box(&module),
            black_box(&root),
        ));
    });
    measure("Rust native", || {
        black_box(rust_ordering_workload());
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
