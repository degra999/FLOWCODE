use std::collections::{BTreeMap, BTreeSet};
use std::hint::black_box;
use std::io::Cursor;
use std::process::Command;
use std::time::{Duration, Instant};

use flowcode::bytecode::{Program, compile as compile_bytecode, run as run_bytecode};
use flowcode::checker::check;
use flowcode::parser::parse;
use flowcode::runtime::run_in;

const SOURCE: &str = r#"use collections
use io
@main
    0 -> set total
    0 -> set counter
    loop 128
        collections.map_new -> collections.put "count" counter -> first
        first -> collections.put "other" 4 -> values
        values -> collections.contains_key "count" -> has_count
        has_count
            yes ->
                total + 1 -> total
            no ->
                total + 0 -> total
        values -> collections.contains_key "missing" -> has_missing
        has_missing
            yes ->
                total + 1 -> total
            no ->
                total + 0 -> total
        values -> collections.get_or "count" 0 -> count
        total + count -> total
        values -> collections.get_or "missing" 5 -> default
        total + default -> total
        values -> collections.keys -> keys
        keys -> loop key
            values -> collections.get_or key 0 -> key_value
            total + key_value -> total
        values -> collections.values -> entries
        entries -> loop entry
            total + entry -> total
        values -> collections.drop "other" -> remaining
        remaining -> collections.count -> size
        total + size -> total
        counter + 1 -> counter
    total -> io.show
"#;
const LOOP_SOURCE: &str = "use io\n@main\n    0 -> set total\n    loop 128\n        total + 1 -> total\n    total -> io.show\n";
const SET_SOURCE: &str = r#"use collections
use io
@main
    0 -> set total
    loop 8
        collections.set_new -> collections.set_add 0 -> set left
        1 -> set index
        loop 15
            left -> collections.set_add index -> left
            index + 1 -> index
        collections.set_new -> collections.set_add 8 -> set right
        9 -> index
        loop 15
            right -> collections.set_add index -> right
            index + 1 -> index
        left -> collections.set_union right -> combined
        combined -> loop value
            total + value -> total
    total -> io.show
"#;
const SAMPLES: usize = 7;
const ITERATIONS: usize = 1_000;

fn rust_map_workload() -> String {
    let mut total = 0i64;
    for iteration in 0..128 {
        let count = black_box(iteration as i64);
        let mut values = BTreeMap::new();
        values.insert("count".to_owned(), count);
        let mut next = values.clone();
        next.insert("other".to_owned(), 4);
        values = next;
        let values = black_box(values);
        if values.contains_key("count") {
            total += 1;
        }
        let has_missing = values.contains_key("missing");
        if has_missing {
            total += 1;
        } else {
            total += 0;
        }
        total += values.get("count").copied().unwrap_or(0);
        total += values.get("missing").copied().unwrap_or(5);
        for key in values.keys() {
            total += values.get(key).copied().unwrap_or(0);
        }
        let entries = values.values().copied().collect::<Vec<_>>();
        for entry in entries {
            total += entry;
        }
        let mut remaining = values.clone();
        remaining.remove("other");
        total += remaining.len() as i64;
    }
    format!("{}\n", black_box(total))
}

fn rust_loop_workload() -> String {
    let mut total = 0i64;
    for _ in 0..128 {
        total += black_box(1i64);
    }
    format!("{}\n", black_box(total))
}

fn rust_set_workload() -> String {
    let mut total = 0i64;
    for _ in 0..8 {
        let mut left = BTreeSet::new();
        for value in 0..16 {
            left.insert(black_box(value));
        }
        let mut right = BTreeSet::new();
        for value in 8..24 {
            right.insert(black_box(value));
        }
        let combined = left.union(&right).copied().collect::<BTreeSet<_>>();
        for value in combined {
            total += value;
        }
    }
    format!("{}\n", black_box(total))
}

fn flowcode_map_workload(module: &flowcode::parser::Module, root: &std::path::Path) -> String {
    let mut output = Vec::new();
    run_in(module, Cursor::new([]), &mut output, root).expect("map workload must run");
    String::from_utf8(output).expect("map output must be UTF-8")
}

fn flowcode_loop_workload(module: &flowcode::parser::Module, root: &std::path::Path) -> String {
    let mut output = Vec::new();
    run_in(module, Cursor::new([]), &mut output, root).expect("loop workload must run");
    String::from_utf8(output).expect("loop output must be UTF-8")
}

fn flowcode_set_workload(module: &flowcode::parser::Module, root: &std::path::Path) -> String {
    let mut output = Vec::new();
    run_in(module, Cursor::new([]), &mut output, root).expect("set workload must run");
    String::from_utf8(output).expect("set output must be UTF-8")
}

fn bytecode_loop_workload(program: &Program) -> String {
    let mut output = Vec::new();
    run_bytecode(program, &mut output).expect("bytecode loop workload must run");
    String::from_utf8(output).expect("bytecode output must be UTF-8")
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
        "FlowCode collection benchmarks | {} | {}-{} | samples={SAMPLES} | iterations/sample={ITERATIONS}",
        rustc_version.trim(),
        std::env::consts::ARCH,
        std::env::consts::OS
    );

    let module = parse(SOURCE).expect("map benchmark must parse");
    check(&module).expect("map benchmark must type-check");
    let loop_module = parse(LOOP_SOURCE).expect("loop benchmark must parse");
    check(&loop_module).expect("loop benchmark must type-check");
    let set_module = parse(SET_SOURCE).expect("set benchmark must parse");
    check(&set_module).expect("set benchmark must type-check");
    let bytecode_program =
        compile_bytecode(&loop_module).expect("loop benchmark must compile to bytecode");
    let flow_loop_result = flowcode_loop_workload(&loop_module, &root);
    let rust_loop_result = rust_loop_workload();
    let bytecode_result = bytecode_loop_workload(&bytecode_program);
    assert_eq!(
        flow_loop_result, rust_loop_result,
        "Rust and FlowCode control workloads must produce identical output"
    );
    assert_eq!(
        bytecode_result, rust_loop_result,
        "Rust and FlowCode bytecode workloads must produce identical output"
    );
    println!("validated control output: {flow_loop_result:?}");
    let flow_set_result = flowcode_set_workload(&set_module, &root);
    let rust_set_result = rust_set_workload();
    assert_eq!(
        flow_set_result, rust_set_result,
        "Rust and FlowCode set workloads must produce identical output"
    );
    println!("validated set output: {flow_set_result:?}");
    let flow_result = flowcode_map_workload(&module, &root);
    let rust_result = rust_map_workload();
    assert_eq!(
        flow_result, rust_result,
        "Rust and FlowCode workloads must produce identical output"
    );
    println!("validated output: {flow_result:?}");

    measure("FlowCode control loop", || {
        black_box(flowcode_loop_workload(
            black_box(&loop_module),
            black_box(&root),
        ));
    });
    measure("Rust control loop", || {
        black_box(rust_loop_workload());
    });
    measure("FlowCode bytecode VM", || {
        black_box(bytecode_loop_workload(black_box(&bytecode_program)));
    });
    measure("FlowCode interpreter", || {
        black_box(flowcode_map_workload(black_box(&module), black_box(&root)));
    });
    measure("Rust native", || {
        black_box(rust_map_workload());
    });
    measure("FlowCode set", || {
        black_box(flowcode_set_workload(
            black_box(&set_module),
            black_box(&root),
        ));
    });
    measure("Rust set", || {
        black_box(rust_set_workload());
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
