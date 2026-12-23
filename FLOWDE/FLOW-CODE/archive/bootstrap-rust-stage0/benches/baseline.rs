use std::hint::black_box;
use std::io::Cursor;
use std::time::{Duration, Instant};

use flowcode::checker::check;
use flowcode::lexer::lex;
use flowcode::parser::{Module, parse};
use flowcode::runtime::run_in;

const SOURCE: &str = "\
@double value:int
    value * 2 -> back
@main
    loop 1000
        123 -> double -> result
";

const SAMPLES: usize = 7;
const LAYOUT_ROWS: usize = 128;

fn main() {
    let iterations = match std::env::var("FLOW_BENCH_ITERATIONS") {
        Ok(value) => value.parse::<usize>().unwrap_or_else(|error| {
            eprintln!("invalid FLOW_BENCH_ITERATIONS: {error}");
            std::process::exit(2);
        }),
        Err(std::env::VarError::NotPresent) => 100,
        Err(error) => {
            eprintln!("cannot read FLOW_BENCH_ITERATIONS: {error}");
            std::process::exit(2);
        }
    };
    if iterations == 0 {
        eprintln!("FLOW_BENCH_ITERATIONS must be greater than zero");
        std::process::exit(2);
    }

    lex(SOURCE).expect("benchmark source must lex");
    let module = parse(SOURCE).expect("benchmark source must parse");
    check(&module).expect("benchmark source must type-check");
    let (aos_module, soa_module) = layout_modules();
    let root = std::env::current_dir().expect("cannot resolve benchmark working directory");
    let aos_output = run_program(&aos_module, &root);
    let soa_output = run_program(&soa_module, &root);
    assert_eq!(
        aos_output, soa_output,
        "AoS and SoA workloads must produce identical results"
    );
    assert_eq!(
        aos_output.trim(),
        "24384",
        "layout workloads must compute the expected sum"
    );

    println!(
        "FlowCode baseline | FlowCode {} | {}-{} | iterations={} | samples={}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::ARCH,
        std::env::consts::OS,
        iterations,
        SAMPLES
    );
    measure("lexer", iterations, || {
        black_box(lex(black_box(SOURCE)).expect("lexer benchmark failed"));
    });
    measure("parser", iterations, || {
        black_box(parse(black_box(SOURCE)).expect("parser benchmark failed"));
    });
    measure("type checker", iterations, || {
        check(black_box(&module)).expect("type checker benchmark failed");
    });
    measure("runtime (1000 loop iterations/run)", iterations, || {
        run_in(black_box(&module), Cursor::new([]), Vec::new(), &root)
            .expect("runtime benchmark failed");
    });
    println!(
        "interpreter layout experiment | rows={LAYOUT_ROWS} | same result={}",
        aos_output.trim()
    );
    measure("AoS record-list traversal", iterations, || {
        black_box(run_program(black_box(&aos_module), &root));
    });
    measure("SoA parallel-list traversal", iterations, || {
        black_box(run_program(black_box(&soa_module), &root));
    });
}

fn layout_modules() -> (Module, Module) {
    let rows = (0..LAYOUT_ROWS)
        .map(|index| format!("Record {index} {}", index * 2))
        .collect::<Vec<_>>()
        .join(", ");
    let ids = (0..LAYOUT_ROWS)
        .map(|index| index.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let values = (0..LAYOUT_ROWS)
        .map(|index| (index * 2).to_string())
        .collect::<Vec<_>>()
        .join(", ");

    let aos = format!(
        "use io\n#Record\n    id:int\n    value:int\n@main\n    [{rows}] -> records\n    0 -> set total\n    records -> loop row\n        total + row.id + row.value -> total\n    total -> io.show\n"
    );
    let soa = format!(
        "use collections\nuse io\n@main\n    [{ids}] -> ids\n    [{values}] -> values\n    0 -> set index\n    0 -> set total\n    ids -> loop id\n        values -> collections.at index | 0 -> value\n        total + id + value -> total\n        index + 1 -> index\n    total -> io.show\n"
    );

    (checked_module(&aos), checked_module(&soa))
}

fn checked_module(source: &str) -> Module {
    let module = parse(source).expect("layout benchmark source must parse");
    check(&module).expect("layout benchmark source must type-check");
    module
}

fn run_program(module: &Module, root: &std::path::Path) -> String {
    let mut output = Vec::new();
    run_in(module, Cursor::new([]), &mut output, root).expect("layout benchmark runtime failed");
    String::from_utf8(output).expect("layout benchmark output must be UTF-8")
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
    let average = samples
        .iter()
        .copied()
        .fold(Duration::ZERO, |total, sample| total + sample)
        / SAMPLES as u32;
    println!(
        "{name}: median {:>10.2} us/op | mean {:>10.2} us/op",
        median.as_secs_f64() * 1_000_000.0 / iterations as f64,
        average.as_secs_f64() * 1_000_000.0 / iterations as f64
    );
}
