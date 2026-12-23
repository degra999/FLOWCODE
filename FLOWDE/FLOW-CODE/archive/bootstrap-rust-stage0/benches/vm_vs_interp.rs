use std::hint::black_box;
use std::io::Cursor;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use flowcode::artifact;
use flowcode::compiler::{Backend, check_module, compile};
use flowcode::diagnostics::SourceFile;
use flowcode::parser::parse;
use flowcode::runtime::run_in;
use flowcode::vm;

const SOURCE: &str = include_str!("../examples/phase1/11-task-summary.flow");
const SAMPLES: usize = 7;
const DEFAULT_ITERATIONS: usize = 1_000;
const TARGET_ROWS_PER_SAMPLE: usize = 20_000;
const SIZES: &[usize] = &[2, 128];

#[derive(Clone, Copy)]
struct Task {
    score: i64,
}

fn rust_task_summary(scores: &[i64]) -> String {
    let mut tasks = Vec::with_capacity(scores.len());
    for &score in scores {
        tasks.push(Task { score });
    }
    let total: i64 = tasks.iter().map(|task| task.score).sum();
    let status = if total >= scores.iter().sum() {
        "target met"
    } else {
        "target not met"
    };
    let values: Vec<&str> = Vec::new();
    let missing = values.first().copied().unwrap_or("missing");
    format!("{total}\n{status}\n{missing}\n")
}

fn interp_task_summary(module: &flowcode::parser::Module, root: &std::path::Path) -> String {
    let mut output = Vec::new();
    run_in(module, Cursor::new([]), &mut output, root).expect("interpreter workload must run");
    String::from_utf8(output).expect("interpreter output must be UTF-8")
}

fn vm_task_summary(program: &artifact::BytecodeProgram, root: &std::path::Path) -> String {
    let mut output = Vec::new();
    let mut stderr = Vec::new();
    vm::run(
        program,
        Cursor::new([]),
        &mut output,
        &mut stderr,
        root,
        false,
        Vec::new(),
        Vec::new(),
    )
    .expect("BytecodeV1 VM workload must run");
    String::from_utf8(output).expect("VM output must be UTF-8")
}

fn main() {
    let minimum_iterations = std::env::var("FLOW_VM_BENCH_ITERATIONS")
        .map(|value| value.parse::<usize>().expect("valid iteration count"))
        .unwrap_or(DEFAULT_ITERATIONS);
    assert!(minimum_iterations > 0);

    let root = std::env::current_dir()
        .expect("benchmark working directory")
        .canonicalize()
        .expect("canonical working directory");
    let rustc_version = Command::new("rustc")
        .arg("--version")
        .output()
        .expect("rustc --version must succeed");
    assert!(rustc_version.status.success());
    let rustc_version = String::from_utf8(rustc_version.stdout).expect("utf8 version");
    println!(
        "BytecodeV1 VM vs AST interpreter vs Rust native | {} | {}-{} | samples={} | target_rows_per_sample={}",
        rustc_version.trim(),
        std::env::consts::ARCH,
        std::env::consts::OS,
        SAMPLES,
        TARGET_ROWS_PER_SAMPLE
    );

    for &rows in SIZES {
        let scores: Vec<_> = if rows == 2 { vec![8, 6] } else { vec![1; rows] };
        let total: i64 = scores.iter().sum();
        let tasks = scores
            .iter()
            .map(|score| format!("Task {score}"))
            .collect::<Vec<_>>()
            .join(", ");
        let source = SOURCE
            .replace("[Task 8, Task 6]", &format!("[{tasks}]"))
            .replace("total >= 14", &format!("total >= {total}"));
        let module = parse(&source).expect("parse");
        let checked = check_module(
            module.clone(),
            vec![SourceFile {
                path: PathBuf::from("bench.flow"),
                text: source.clone(),
            }],
        )
        .expect("check");

        let compile_start = Instant::now();
        let built = compile(&checked, Backend::BytecodeV1).expect("BytecodeV1 compile");
        let compile_elapsed = compile_start.elapsed();
        let bytes = built.as_bytes().expect("bytes");
        let decode_start = Instant::now();
        let program = artifact::decode(bytes).expect("decode");
        let decode_elapsed = decode_start.elapsed();

        let interp_out = interp_task_summary(&module, &root);
        let vm_out = vm_task_summary(&program, &root);
        let rust_out = rust_task_summary(&scores);
        assert_eq!(interp_out, rust_out, "interpreter vs Rust mismatch");
        assert_eq!(vm_out, rust_out, "BytecodeV1 VM vs Rust mismatch");

        let iterations = minimum_iterations.max(TARGET_ROWS_PER_SAMPLE / rows);
        println!(
            "rows={rows} | iterations={iterations} | artifact_bytes={} | compile={:.2} us | decode={:.2} us | output={:?}",
            bytes.len(),
            compile_elapsed.as_secs_f64() * 1_000_000.0,
            decode_elapsed.as_secs_f64() * 1_000_000.0,
            vm_out
        );
        measure("AST interpreter", iterations, || {
            black_box(interp_task_summary(black_box(&module), black_box(&root)));
        });
        measure("BytecodeV1 VM", iterations, || {
            black_box(vm_task_summary(black_box(&program), black_box(&root)));
        });
        measure("Rust native", iterations, || {
            black_box(rust_task_summary(black_box(&scores)));
        });
    }
}

fn measure(name: &str, iterations: usize, mut operation: impl FnMut()) {
    operation();
    let mut samples = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let start = Instant::now();
        for _ in 0..iterations {
            operation();
        }
        samples.push(start.elapsed());
    }
    samples.sort_unstable();
    let median = samples[SAMPLES / 2];
    let mean = samples
        .iter()
        .copied()
        .fold(Duration::ZERO, |acc, d| acc + d)
        / SAMPLES as u32;
    println!(
        "{name}: median {:>10.2} us/run | mean {:>10.2} us/run",
        median.as_secs_f64() * 1_000_000.0 / iterations as f64,
        mean.as_secs_f64() * 1_000_000.0 / iterations as f64
    );
}
