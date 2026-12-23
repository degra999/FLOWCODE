use std::hint::black_box;
use std::io::Cursor;
use std::process::Command;
use std::time::{Duration, Instant};

use flowcode::checker::check;
use flowcode::parser::parse;
use flowcode::runtime::run_in;

const SOURCE: &str = "use collections\nuse io\nuse text\n@main\n    0 -> set total\n    loop 128\n        \"hé🙂\" -> text.append \"!\" -> appended\n        appended -> text.remove_last -> removed_last\n        \"hé🙂\" -> text.insert 1 \"!\" | \"\" -> inserted\n        inserted -> text.remove 1 | \"\" -> removed\n        \"hé🙂\" -> text.contains \"🙂\" -> contains\n        \"hé🙂\" -> text.starts_with \"hé\" -> starts\n        \"hé🙂\" -> text.ends_with \"🙂\" -> ends\n        \"hé🙂\" -> text.find \"🙂\" | 0 -> byte_index\n        total + byte_index -> total\n        contains\n            yes ->\n                total + 1 -> total\n            no ->\n                total + 0 -> total\n        starts\n            yes ->\n                total + 1 -> total\n            no ->\n                total + 0 -> total\n        ends\n            yes ->\n                total + 1 -> total\n            no ->\n                total + 0 -> total\n        removed_last -> text.byte_length -> length\n        total + length -> total\n        removed -> collections.count -> scalar_count\n        total + scalar_count -> total\n        \"hé🙂\" -> text.bytes -> utf8_bytes\n        utf8_bytes -> collections.count -> byte_count\n        total + byte_count -> total\n    total -> io.show\n";
const SAMPLES: usize = 7;
const ITERATIONS: usize = 1_000;

fn rust_text_workload() -> String {
    let input = black_box("hé🙂");
    let mut total = 0i64;
    for _ in 0..128 {
        let appended = format!("{input}!");
        let mut removed_last = appended.clone();
        if let Some((index, _)) = removed_last.char_indices().next_back() {
            removed_last.truncate(index);
        }
        let index = input.char_indices().nth(1).map_or(input.len(), |(i, _)| i);
        let inserted = format!("{}!{}", &input[..index], &input[index..]);
        let index = inserted
            .char_indices()
            .nth(1)
            .map_or(inserted.len(), |(i, _)| i);
        let removed = format!(
            "{}{}",
            &inserted[..index],
            &inserted[index + inserted[index..].chars().next().unwrap().len_utf8()..]
        );
        let contains = input.contains("🙂");
        let starts = input.starts_with("hé");
        let ends = input.ends_with("🙂");
        let byte_index = input.find("🙂").map_or(0, |index| index as i64);
        total += byte_index;
        total += i64::from(contains);
        total += i64::from(starts);
        total += i64::from(ends);
        total += removed_last.len() as i64;
        total += removed.chars().count() as i64;
        let utf8_bytes: Vec<i64> = input
            .as_bytes()
            .iter()
            .map(|byte| i64::from(*byte))
            .collect();
        total += utf8_bytes.len() as i64;
    }
    format!("{}\n", black_box(total))
}

fn flowcode_text_workload(module: &flowcode::parser::Module, root: &std::path::Path) -> String {
    let mut output = Vec::new();
    run_in(module, Cursor::new([]), &mut output, root).expect("text workload must run");
    String::from_utf8(output).expect("text output must be UTF-8")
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
        "FlowCode text stdlib | {} | {}-{} | operations/run=1,536 | samples={SAMPLES} | iterations/sample={ITERATIONS}",
        rustc_version.trim(),
        std::env::consts::ARCH,
        std::env::consts::OS
    );

    let module = parse(SOURCE).expect("text benchmark must parse");
    check(&module).expect("text benchmark must type-check");
    let flow_result = flowcode_text_workload(&module, &root);
    let rust_result = rust_text_workload();
    assert_eq!(
        flow_result, rust_result,
        "Rust and FlowCode workloads must produce identical output"
    );
    println!("validated output: {flow_result:?}");

    measure("FlowCode interpreter", || {
        black_box(flowcode_text_workload(black_box(&module), black_box(&root)));
    });
    measure("Rust native", || {
        black_box(rust_text_workload());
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
