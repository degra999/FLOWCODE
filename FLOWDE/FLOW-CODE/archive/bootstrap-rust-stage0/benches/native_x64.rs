#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod linux_x64 {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::process::{Command, Output};
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    const LIMIT: i64 = 50_000;
    const SAMPLES: usize = 7;
    const RUNS_PER_SAMPLE: usize = 10;

    struct TempExecutable(PathBuf);

    impl Drop for TempExecutable {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    fn run_child(path: &std::path::Path, rust_workload: bool) -> Output {
        let mut command = Command::new(path);
        if rust_workload {
            command.arg("--rust-workload");
        }
        command.output().expect("execute benchmark workload")
    }

    fn verify_output(output: Output) {
        assert!(output.status.success(), "workload failed: {output:?}");
        assert_eq!(
            output.stdout, b"1250025000\n",
            "workload output differed from expected sum"
        );
        assert!(output.stderr.is_empty(), "unexpected stderr: {output:?}");
    }

    fn run_sample(path: &std::path::Path, rust_workload: bool) -> Duration {
        let start = Instant::now();
        for _ in 0..RUNS_PER_SAMPLE {
            let output = run_child(path, rust_workload);
            verify_output(output);
        }
        start.elapsed() / RUNS_PER_SAMPLE as u32
    }

    fn summarize(samples: &mut [Duration]) -> (Duration, Duration) {
        samples.sort_unstable();
        let median = samples[samples.len() / 2];
        let mean = samples.iter().copied().sum::<Duration>() / samples.len() as u32;
        (median, mean)
    }

    fn format_us(duration: Duration) -> f64 {
        duration.as_secs_f64() * 1_000_000.0
    }

    pub fn run() {
        let args: Vec<String> = std::env::args().collect();
        if args.get(1).is_some_and(|arg| arg == "--rust-workload") {
            let limit = std::hint::black_box(LIMIT);
            let mut i = 0_i64;
            let mut total = 0_i64;
            while i < limit {
                i += 1;
                total += i;
            }
            println!("{total}");
            return;
        }

        let source = format!(
            "use io\n\n@main\n    0 -> set i\n    0 -> set total\n    loop i < {LIMIT}\n        i + 1 -> i\n        total + i -> total\n    total -> io.show\n"
        );
        let module = flowcode::parser::parse(&source).expect("parse FlowCode workload");
        let checked = flowcode::compiler::check_module(module, Vec::new()).expect("type check");
        let mut ir = flowcode::ir::lower_project(&checked).expect("lower to Typed IR");
        flowcode::ir::verify(&ir).expect("verify Typed IR");
        flowcode::ir::optimize(&mut ir).expect("optimize Typed IR");

        let compile_start = Instant::now();
        let elf = flowcode::native_x64::compile_elf64(&ir).expect("compile native ELF64");
        let compile_time = compile_start.elapsed();

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let native_path = std::env::temp_dir().join(format!(
            "flowcode-native-bench-{}-{stamp}",
            std::process::id()
        ));
        fs::write(&native_path, &elf).expect("write native executable");
        let mut permissions = fs::metadata(&native_path)
            .expect("stat native executable")
            .permissions();
        permissions.set_mode(0o700);
        fs::set_permissions(&native_path, permissions).expect("set executable permissions");
        let native_executable = TempExecutable(native_path);

        let rust_executable = std::env::current_exe().expect("locate Rust benchmark executable");

        let native_warmup = run_child(&native_executable.0, false);
        verify_output(native_warmup);
        let rust_warmup = run_child(&rust_executable, true);
        verify_output(rust_warmup);

        let mut native_samples = (0..SAMPLES)
            .map(|_| run_sample(&native_executable.0, false))
            .collect::<Vec<_>>();
        let mut rust_samples = (0..SAMPLES)
            .map(|_| run_sample(&rust_executable, true))
            .collect::<Vec<_>>();
        let (native_median, native_mean) = summarize(&mut native_samples);
        let (rust_median, rust_mean) = summarize(&mut rust_samples);

        println!(
            "FlowCode native ELF64 vs Rust native executable | rustc {} | Linux x86_64 | \
             workload=sum(1..={LIMIT}), runs/sample={RUNS_PER_SAMPLE}, samples={SAMPLES}",
            rustc_version()
        );
        println!(
            "FlowCode native compile: {:.2} us | ELF size: {} bytes",
            format_us(compile_time),
            elf.len()
        );
        println!(
            "Native process median/mean: {:.2}/{:.2} us/run",
            format_us(native_median),
            format_us(native_mean)
        );
        println!(
            "Rust process median/mean: {:.2}/{:.2} us/run",
            format_us(rust_median),
            format_us(rust_mean)
        );
        println!(
            "Both child processes produced exactly: 1250025000\\n; process startup is included."
        );
    }

    fn rustc_version() -> String {
        let output = Command::new("rustc")
            .arg("--version")
            .output()
            .expect("query rustc version");
        assert!(
            output.status.success(),
            "rustc --version failed: {output:?}"
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }
}

fn main() {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    linux_x64::run();

    #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
    println!("native_x64 benchmark: N/A outside Linux x86_64");
}
