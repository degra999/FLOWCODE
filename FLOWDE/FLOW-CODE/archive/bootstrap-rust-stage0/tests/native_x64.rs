#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod linux_x64 {
    use std::fs;
    use std::io::Cursor;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Instant, SystemTime, UNIX_EPOCH};

    use flowcode::artifact;
    use flowcode::compiler::{self, Backend};
    use flowcode::ir;
    use flowcode::native_x64;
    use flowcode::parser;
    use flowcode::runtime;
    use flowcode::vm;

    fn unique_bin_path(label: &str) -> PathBuf {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("flowcode_native_{label}_{nanos}_{seq}"))
    }

    fn build_and_run_native(label: &str, src: &str) -> (i32, String, String, usize) {
        let module = parser::parse(src).expect("parse");
        let checked = compiler::check_module(module, Vec::new()).expect("check");
        let mut ir_mod = ir::lower_project(&checked).expect("lower IR");
        ir::verify(&ir_mod).expect("verify IR");
        ir::optimize(&mut ir_mod).expect("optimize IR");
        let elf = native_x64::compile_elf64(&ir_mod).expect("compile ELF64");
        let size = elf.len();
        assert_eq!(&elf[..4], b"\x7fELF");
        assert_eq!(
            u32::from_le_bytes(elf[68..72].try_into().expect("ELF program flags")),
            5,
            "ELF load segment should be readable/executable but not writable"
        );

        let bin = unique_bin_path(label);
        fs::write(&bin, &elf).expect("write ELF binary");
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).expect("chmod +x");

        let out = Command::new(&bin).output().expect("execute native ELF64");
        let _ = fs::remove_file(&bin);
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
            size,
        )
    }

    fn run_interp_and_vm(src: &str) -> String {
        let module = parser::parse(src).expect("parse");
        let checked = compiler::check_module(module.clone(), Vec::new()).expect("check");
        let mut interp_out = Vec::new();
        runtime::run(&module, Cursor::new(Vec::<u8>::new()), &mut interp_out).expect("interp");

        let compiled = compiler::compile(&checked, Backend::BytecodeV1).expect("compile vm");
        let decoded = artifact::decode(compiled.as_bytes().expect("bytes")).expect("decode");
        let mut vm_out = Vec::new();
        let mut vm_err = Vec::new();
        vm::run(
            &decoded,
            Cursor::new(Vec::<u8>::new()),
            &mut vm_out,
            &mut vm_err,
            ".",
            false,
            Vec::new(),
            Vec::new(),
        )
        .expect("vm");

        let interp_s = String::from_utf8(interp_out).expect("utf8");
        let vm_s = String::from_utf8(vm_out).expect("utf8");
        assert_eq!(interp_s, vm_s, "interp and vm must match");
        vm_s
    }

    #[test]
    fn native_x64_executes_hello_int_bool_and_matches_interp_and_vm() {
        let src = r#"
use io

@main
    "Halo Native" -> io.show
    42 -> io.show
    0 - 1234567890 -> io.show
    true -> io.show
    false -> io.show
    20 + 22 -> io.show
    10 < 20 -> io.show
    10 == 20 -> io.show
"#;
        let expected = run_interp_and_vm(src);
        let (code, stdout, stderr, size) = build_and_run_native("hello", src);
        assert_eq!(code, 0, "stderr: {stderr}");
        assert_eq!(stderr, "");
        assert_eq!(stdout, expected);
        assert!(
            size < 3072,
            "expected tiny ELF64 binary with W^X arena/list/string runtime, got {size} bytes"
        );
    }

    #[test]
    fn native_x64_executes_loops_branches_and_recursive_fibonacci() {
        let src = r#"
use io

@fib n:int
    n <= 1
        yes ->
            n -> back
        no ->
            n - 1 -> a
            n - 2 -> b
            a -> fib -> fa
            b -> fib -> fb
            fa + fb -> back

@sum_to limit:int
    0 -> set i
    0 -> set acc
    loop i < limit
        i + 1 -> i
        i == 5
            yes ->
                next
        acc + i -> acc
        i == 10
            yes ->
                stop
    acc -> back

@main
    10 -> fib -> io.show
    20 -> fib -> io.show
    100 -> sum_to -> io.show
    0 -> set c
    loop 4
        c + 3 -> c
    c -> io.show
"#;
        let expected = run_interp_and_vm(src);
        let (code, stdout, stderr, size) = build_and_run_native("fib", src);
        assert_eq!(code, 0, "stderr: {stderr}");
        assert_eq!(stderr, "");
        assert_eq!(stdout, expected);
        assert_eq!(stdout, "55\n6765\n50\n12\n");
        assert!(
            size < 4096,
            "expected compact ELF64 binary, got {size} bytes"
        );
    }

    #[test]
    fn native_x64_catches_division_by_zero_and_integer_overflow() {
        let div0_src = r#"
use io

@boom x:int y:int
    x / y -> back

@main
    boom 10 0 -> io.show
"#;
        let (code, _out, err, _sz) = build_and_run_native("div0", div0_src);
        assert_eq!(code, 1);
        assert!(err.contains("division by zero"), "unexpected stderr: {err}");

        let ovf_src = r#"
use io

@add_it a:int b:int
    a + b -> back

@main
    9223372036854775807 -> max
    add_it max 1 -> io.show
"#;
        let (code, _out, err, _sz) = build_and_run_native("ovf", ovf_src);
        assert_eq!(code, 1);
        assert!(err.contains("integer overflow"), "unexpected stderr: {err}");
    }

    #[test]
    fn native_x64_rejects_unsupported_features_explicitly() {
        let float_src = r#"
use io

@main
    1.5 -> io.show
"#;
        let module = parser::parse(float_src).expect("parse");
        let checked = compiler::check_module(module, Vec::new()).expect("check");
        let ir_mod = ir::lower_project(&checked).expect("lower IR");
        let err = native_x64::compile_elf64(&ir_mod).expect_err("float should be rejected");
        assert!(err.message.contains("native-x64 backend does not support"));
    }

    #[test]
    fn native_x64_rejects_unverified_ir_without_panicking() {
        use flowcode::ir::FunctionId;

        let module = parser::parse("use io\n@main\n    1 -> io.show\n").expect("parse");
        let checked = compiler::check_module(module, Vec::new()).expect("check");
        let mut ir_mod = ir::lower_project(&checked).expect("lower");
        ir_mod.entry = FunctionId(usize::MAX);

        let err = native_x64::compile_elf64(&ir_mod).expect_err("invalid IR must be rejected");
        assert!(err.message.contains("invalid IR"));
    }

    #[test]
    fn native_x64_runs_tight_integer_loop_with_verified_timing() {
        let src = r#"
use io

@main
    0 -> set i
    0 -> set total
    loop i < 50000
        i + 1 -> i
        total + i -> total
    total -> io.show
"#;
        let module = parser::parse(src).expect("parse");
        let checked = compiler::check_module(module.clone(), Vec::new()).expect("check");
        let mut ir_mod = ir::lower_project(&checked).expect("lower");
        ir::verify(&ir_mod).expect("verify");
        ir::optimize(&mut ir_mod).expect("optimize");
        let elf = native_x64::compile_elf64(&ir_mod).expect("compile elf");
        let bin = unique_bin_path("bench");
        fs::write(&bin, &elf).expect("write");
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).expect("chmod");

        let t0 = Instant::now();
        let out = Command::new(&bin).output().expect("run native");
        let native_us = t0.elapsed().as_micros();
        let _ = fs::remove_file(&bin);
        assert_eq!(out.status.code(), Some(0));
        assert_eq!(String::from_utf8_lossy(&out.stdout), "1250025000\n");

        // VM comparison on the same workload
        let compiled = compiler::compile(&checked, Backend::BytecodeV1).expect("compile vm");
        let decoded = artifact::decode(compiled.as_bytes().expect("bytes")).expect("decode");
        let mut vm_out = Vec::new();
        let mut vm_err = Vec::new();
        let t1 = Instant::now();
        vm::run(
            &decoded,
            Cursor::new(Vec::<u8>::new()),
            &mut vm_out,
            &mut vm_err,
            ".",
            false,
            Vec::new(),
            Vec::new(),
        )
        .expect("vm");
        let vm_us = t1.elapsed().as_micros();
        assert_eq!(String::from_utf8_lossy(&vm_out), "1250025000\n");
        println!(
            "sum(1..=50000): elf={} bytes, native_proc={} us, vm_inproc={} us",
            elf.len(),
            native_us,
            vm_us
        );
    }

    fn run_interp_and_vm_both(src: &str) -> (String, String) {
        let module = parser::parse(src).expect("parse");
        let checked = compiler::check_module(module.clone(), Vec::new()).expect("check");
        let mut interp_out = Vec::new();
        let mut interp_err = Vec::new();
        runtime::run_in_with_process_and_args_and_stderr(
            &module,
            Cursor::new(Vec::<u8>::new()),
            &mut interp_out,
            &mut interp_err,
            ".",
            false,
            Vec::new(),
        )
        .expect("interp");

        let compiled = compiler::compile(&checked, Backend::BytecodeV1).expect("compile vm");
        let decoded = artifact::decode(compiled.as_bytes().expect("bytes")).expect("decode");
        let mut vm_out = Vec::new();
        let mut vm_err = Vec::new();
        vm::run(
            &decoded,
            Cursor::new(Vec::<u8>::new()),
            &mut vm_out,
            &mut vm_err,
            ".",
            false,
            Vec::new(),
            Vec::new(),
        )
        .expect("vm");

        let io_s = String::from_utf8(interp_out).expect("utf8");
        let ie_s = String::from_utf8(interp_err).expect("utf8");
        let vo_s = String::from_utf8(vm_out).expect("utf8");
        let ve_s = String::from_utf8(vm_err).expect("utf8");
        assert_eq!(io_s, vo_s, "interp and vm stdout must match");
        assert_eq!(ie_s, ve_s, "interp and vm stderr must match");
        (vo_s, ve_s)
    }

    #[test]
    fn native_x64_strings_arena_concat_write_and_stderr_match_vm() {
        let src = r#"
use io
use text

@greet name:string
    text.append "Halo, " name -> back

@main
    "Flowork" -> who
    greet who -> msg
    msg -> io.show
    text.append msg "!" -> excited
    io.write excited
    io.write "\n"
    text.byte_length msg -> io.show
    text.is_empty "" -> io.show
    text.is_empty msg -> io.show
    msg == "Halo, Flowork" -> io.show
    msg != "Lain" -> io.show
    "peringatan native" -> io.show_error
"#;
        let (exp_out, exp_err) = run_interp_and_vm_both(src);
        let (code, stdout, stderr, size) = build_and_run_native("strings", src);
        assert_eq!(code, 0, "stderr: {stderr}");
        assert_eq!(stdout, exp_out);
        assert_eq!(stderr, exp_err);
        assert!(
            size < 4096,
            "expected compact ELF64 binary, got {size} bytes"
        );
    }

    #[test]
    fn native_x64_structs_enums_match_and_bitwise_match_vm() {
        let src = r#"
use io
use math

#Point
    x:int
    y:int

#Expr
    Lit value:int
    Add left:#Expr right:#Expr
    Zero

@make_point x:int y:int
    Point x y -> back

@eval node:#Expr
    node -> match
        Lit v ->
            v -> back
        Add l r ->
            eval l -> lv
            eval r -> rv
            lv + rv -> back
        Zero ->
            0 -> back

@main
    make_point 19 23 -> p
    p.x + p.y -> io.show
    Expr.Lit 10 -> e1
    Expr.Lit 32 -> e2
    Expr.Add e1 e2 -> tree
    eval tree -> io.show
    eval Expr.Zero -> io.show
    math.bit_xor 15 6 -> io.show
    math.bit_and 15 6 -> io.show
    0 - 1 -> neg1
    0 - 5 -> neg5
    math.shr_u neg1 60 -> io.show
    math.shr_u 16 neg5 -> io.show
    math.shr_u 16 100 -> io.show
"#;
        let (exp_out, exp_err) = run_interp_and_vm_both(src);
        let (code, stdout, stderr, _size) = build_and_run_native("structs_enums", src);
        assert_eq!(code, 0, "stderr: {stderr}");
        assert_eq!(stdout, exp_out);
        assert_eq!(stderr, exp_err);
        assert_eq!(stdout, "42\n42\n0\n9\n6\n15\n16\n0\n");
    }

    #[test]
    fn native_x64_elf64_enforces_wx_segments() {
        let src = "use io\n@main\n    \"wx\" -> io.show\n";
        let module = parser::parse(src).expect("parse");
        let checked = compiler::check_module(module, Vec::new()).expect("check");
        let mut ir_mod = ir::lower_project(&checked).expect("lower");
        ir::verify(&ir_mod).expect("verify");
        ir::optimize(&mut ir_mod).expect("optimize");
        let elf = native_x64::compile_elf64(&ir_mod).expect("compile");
        let phnum = u16::from_le_bytes(elf[56..58].try_into().expect("phnum"));
        assert_eq!(phnum, 2);
        let seg1_flags = u32::from_le_bytes(elf[68..72].try_into().expect("seg1 flags"));
        let seg2_flags = u32::from_le_bytes(elf[124..128].try_into().expect("seg2 flags"));
        assert_eq!(seg1_flags, 5, "code/rodata segment must be PF_R | PF_X");
        assert_eq!(seg2_flags, 6, ".bss segment must be PF_R | PF_W");
    }

    fn build_and_run_native_with_args(
        label: &str,
        src: &str,
        args: &[&str],
    ) -> (i32, String, String) {
        let module = parser::parse(src).expect("parse");
        let checked = compiler::check_module(module, Vec::new()).expect("check");
        let mut ir_mod = ir::lower_project(&checked).expect("lower IR");
        ir::verify(&ir_mod).expect("verify IR");
        ir::optimize(&mut ir_mod).expect("optimize IR");
        let elf = native_x64::compile_elf64(&ir_mod).expect("compile ELF64");

        let bin = unique_bin_path(label);
        fs::write(&bin, &elf).expect("write ELF binary");
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).expect("chmod +x");

        let out = Command::new(&bin)
            .args(args)
            .output()
            .expect("execute native ELF64");
        let _ = fs::remove_file(&bin);
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    #[test]
    fn native_x64_lists_loop_each_option_and_fallback_match_vm() {
        let src = r#"
use io
use collections
use option

@main
    [10, 20, 30] -> xs
    collections.add xs 40 -> ys
    collections.count xs -> io.show
    collections.count ys -> io.show
    collections.at ys 2 -> option.unwrap -> io.show
    collections.at ys 99 | 777 -> io.show
    collections.at ys (0 - 1) | 888 -> io.show
    0 -> set sum
    ys -> loop v
        v == 20
            yes ->
                next
        v == 40
            yes ->
                stop
        sum + v -> sum
    sum -> io.show
"#;
        // Bind negative index without parentheses in FlowCode syntax.
        let src = src.replace("(0 - 1)", "neg1").replace(
            "collections.at ys neg1 | 888 -> io.show",
            "0 - 1 -> neg1\n    collections.at ys neg1 | 888 -> io.show",
        );
        let (exp_out, exp_err) = run_interp_and_vm_both(&src);
        let (code, stdout, stderr, _size) = build_and_run_native("lists", &src);
        assert_eq!(code, 0, "stderr: {stderr}");
        assert_eq!(stdout, exp_out);
        assert_eq!(stderr, exp_err);
        assert_eq!(stdout, "3\n4\n30\n777\n888\n40\n");
    }

    #[test]
    fn native_x64_sys_args_and_fs_syscalls_round_trip() {
        let dir = unique_bin_path("fs_dir");
        fs::create_dir_all(&dir).expect("mkdir");
        let text_file = dir.join("note.txt");
        let big_file = dir.join("big.txt");
        let bin_file = dir.join("raw.bin");
        let missing_file = dir.join("does_not_exist.txt");

        // >64 KiB file verifies automatic buffer doubling in `_rt_fs_read`.
        let big_payload = "Flowork!".repeat(10_000); // 80,000 bytes
        fs::write(&big_file, &big_payload).expect("write big file");

        let src = r#"
use io
use sys
use fs
use text
use collections
use option
use result

@main
    sys.args -> args
    collections.count args -> io.show
    args -> loop a
        a -> io.show
    collections.at args 0 -> option.unwrap -> note_path
    collections.at args 1 -> option.unwrap -> big_path
    collections.at args 2 -> option.unwrap -> bin_path
    collections.at args 3 -> option.unwrap -> missing_path

    fs.write "Halo Kernel Native\n" note_path -> result.unwrap
    fs.read note_path -> result.unwrap -> io.write

    fs.read big_path -> result.unwrap -> big_data
    text.byte_length big_data -> io.show

    fs.read missing_path | "MISSING" -> io.show

    fs.write_bytes [0, 65, 255, 10] bin_path -> result.unwrap
    fs.read_bytes bin_path -> result.unwrap -> raw_bytes
    collections.count raw_bytes -> io.show
    raw_bytes -> loop rb
        rb -> io.show
    fs.read_bytes missing_path -> result.is_err -> io.show
    fs.write_bytes [256] bin_path -> bad_res
    bad_res -> result.unwrap
"#;
        // Handle expected bad byte error cleanly via a separate tiny program for exit 1 check,
        // and keep the happy-path program returning 0.
        let happy_src = src.replace(
            "    fs.write_bytes [256] bin_path -> bad_res\n    bad_res -> result.unwrap\n",
            "",
        );
        let t_s = text_file.to_string_lossy().into_owned();
        let b_s = big_file.to_string_lossy().into_owned();
        let r_s = bin_file.to_string_lossy().into_owned();
        let m_s = missing_file.to_string_lossy().into_owned();

        let (code, stdout, stderr) =
            build_and_run_native_with_args("sys_fs", &happy_src, &[&t_s, &b_s, &r_s, &m_s]);
        assert_eq!(code, 0, "stderr: {stderr}");
        assert_eq!(stderr, "");
        assert_eq!(
            stdout,
            format!(
                "4\n{t_s}\n{b_s}\n{r_s}\n{m_s}\nHalo Kernel Native\n80000\nMISSING\n4\n0\n65\n255\n10\ntrue\n"
            )
        );
        assert_eq!(
            fs::read(&bin_file).expect("read raw.bin"),
            vec![0, 65, 255, 10]
        );

        // Out-of-range byte in `fs.write_bytes` must fail as Err(#IoError).
        let (bad_code, _bad_out, bad_err) =
            build_and_run_native_with_args("sys_fs_bad_byte", src, &[&t_s, &b_s, &r_s, &m_s]);
        assert_eq!(bad_code, 1);
        assert!(
            bad_err.contains("result.unwrap on Err"),
            "unexpected stderr: {bad_err}"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn native_x64_maps_and_immutability_match_vm() {
        let src = r#"
use io
use collections
use option

@main
    ["beta": 2, "alpha": 1] -> m0
    collections.map_new -> collections.put "" 0 -> collections.clear -> m_empty
    collections.count m_empty -> io.show
    collections.count m0 -> io.show
    collections.contains_key m0 "alpha" -> io.show
    collections.contains_key m0 "gamma" -> io.show
    collections.get_or m0 "beta" 99 -> io.show
    collections.get_or m0 "gamma" 99 -> io.show
    collections.get m0 "alpha" -> option.unwrap -> io.show
    collections.get m0 "missing" | 777 -> io.show

    // Overwrite and head/middle/tail inserts must preserve older immutable map versions.
    collections.put m0 "beta" 200 -> m1
    collections.put m1 "00" 9 -> m1a
    collections.put m1a "am" 5 -> m1b
    collections.put m1b "gamma" 3 -> m2
    collections.get_or m0 "beta" 0 -> io.show
    collections.get_or m1 "beta" 0 -> io.show
    collections.count m0 -> io.show
    collections.count m2 -> io.show
    collections.get_or m2 "00" 0 -> io.show
    collections.get_or m2 "am" 0 -> io.show
    collections.get_or m2 "gamma" 0 -> io.show
    collections.get_or m2 "alpha" 0 -> io.show
    collections.clear m2 -> m3
    collections.count m3 -> io.show
    collections.count m2 -> io.show
"#;
        let (exp_out, exp_err) = run_interp_and_vm_both(src);
        let (code, stdout, stderr, _size) = build_and_run_native("maps", src);
        assert_eq!(code, 0, "stderr: {stderr}");
        assert_eq!(stdout, exp_out);
        assert_eq!(stderr, exp_err);
    }

    #[test]
    fn native_x64_format_string_convert_and_text_helpers_match_vm() {
        let src = r#"
use io
use text
use convert
use collections
use option
use result

@main
    "Flowork" -> name
    42 -> answer
    true -> ok_flag
    false -> no_flag
    "name=$name answer=$answer ok=$ok_flag no=$no_flag" -> io.show
    convert.to_str 0 -> io.show
    0 - 9223372036854775807 -> almost_min
    almost_min - 1 -> i64_min
    convert.to_str i64_min -> io.show
    convert.to_str ok_flag -> io.show
    convert.to_str no_flag -> io.show

    convert.to_int "12345" -> result.unwrap -> io.show
    convert.to_int "+99" -> result.unwrap -> io.show
    convert.to_int "-42" -> result.unwrap -> io.show
    convert.to_int "-9223372036854775808" -> result.unwrap -> io.show
    convert.to_int "9223372036854775807" -> result.unwrap -> io.show
    convert.to_int "" -> result.is_err -> io.show
    convert.to_int "-" -> result.is_err -> io.show
    convert.to_int "9223372036854775808" -> result.is_err -> io.show
    convert.to_int "-9223372036854775809" -> result.is_err -> io.show
    convert.to_int "12x" -> result.is_err -> io.show
    convert.to_int " 12" -> result.is_err -> io.show
    convert.to_int "7" -> result.is_ok -> io.show

    "  \t hello flowork \r\n " -> raw
    text.trim raw -> trimmed
    trimmed -> io.show
    text.trim "   " -> text.is_empty -> io.show
    text.starts_with trimmed "hello" -> io.show
    text.starts_with trimmed "flow" -> io.show
    text.ends_with trimmed "flowork" -> io.show
    text.ends_with trimmed "hello" -> io.show
    text.contains trimmed "lo fl" -> io.show
    text.contains trimmed "xyz" -> io.show
    text.find trimmed "flow" -> option.unwrap -> io.show
    text.find trimmed "missing" | 999 -> io.show
    text.find trimmed "" -> option.unwrap -> io.show

    text.bytes "AB!" -> bs
    collections.count bs -> io.show
    bs -> loop b
        b -> io.show

    text.split ",a,,b," "," -> parts
    collections.count parts -> io.show
    parts -> loop p
        text.append "[" p -> p2
        text.append p2 "]" -> io.show
    text.split "" "," -> collections.count -> io.show
    text.split "hé" "" -> uchars
    collections.count uchars -> io.show
    uchars -> loop ch
        ch -> io.show

    text.replace "foo bar foo!" "foo" "FLOW" -> io.show
    text.replace "abc" "" "Z" -> io.show
    text.replace "aaaa" "aa" "b" -> io.show
"#;
        let (exp_out, exp_err) = run_interp_and_vm_both(src);
        let (code, stdout, stderr, _size) = build_and_run_native("text_convert", src);
        assert_eq!(code, 0, "stderr: {stderr}");
        assert_eq!(stdout, exp_out);
        assert_eq!(stderr, exp_err);
    }

    #[test]
    fn native_x64_list_helpers_predicates_wrapping_mul_and_debug_fail() {
        let src = r#"
use io
use collections
use option
use result
use math

@main
    [1, 2] -> a
    [3, 4, 5] -> b
    collections.extend a b -> ab
    collections.count ab -> io.show
    collections.last ab -> option.unwrap -> io.show
    collections.remove_last ab -> shorter
    collections.count shorter -> io.show
    collections.count ab -> io.show
    collections.clear shorter -> empty
    collections.count empty -> io.show
    collections.last empty -> option.is_none -> io.show
    collections.last ab -> option.is_some -> io.show
    collections.remove_last empty -> collections.count -> io.show
    math.wrapping_mul 9223372036854775807 2 -> io.show
    collections.at ab 0 -> option.is_some -> io.show
    collections.at ab 99 -> option.is_none -> io.show
"#;
        let (exp_out, exp_err) = run_interp_and_vm_both(src);
        let (code, stdout, stderr, _size) = build_and_run_native("list_helpers", src);
        assert_eq!(code, 0, "stderr: {stderr}");
        assert_eq!(stdout, exp_out);
        assert_eq!(stderr, exp_err);

        let fail_src = r#"
use debug

@main
    debug.fail "stop kernel"
"#;
        let (fcode, _fout, ferr, _fsz) = build_and_run_native("debug_fail", fail_src);
        assert_eq!(fcode, 1);
        assert!(ferr.contains("stop kernel"), "unexpected stderr: {ferr}");
    }

    #[test]
    fn native_x64_batch4_text_remove_contains_and_flatten_match_vm() {
        let src = r#"
use io
use text
use collections
use result

@main
    // text.remove_last on empty, ASCII, 2-byte UTF-8, and 4-byte emoji
    text.remove_last "" -> io.show
    text.remove_last "abc" -> io.show
    text.remove_last "hé" -> io.show
    text.remove_last "a😀" -> io.show
    text.remove_last "é" -> io.show

    // text.remove on ASCII, multi-byte UTF-8, emoji, and bounds errors
    text.remove "abc" 0 | "ERR" -> io.show
    text.remove "abc" 2 | "ERR" -> io.show
    text.remove "héllo" 1 | "ERR" -> io.show
    text.remove "a😀b" 1 | "ERR" -> io.show
    text.remove "a😀b" 2 | "ERR" -> io.show
    text.remove "abc" 3 -> result.is_err -> io.show
    0 - 1 -> neg1
    text.remove "abc" neg1 -> result.is_err -> io.show
    text.remove "" 0 | "EMPTY_ERR" -> io.show

    // collections.contains on int, bool, and string lists
    [10, 20, 30] -> nums
    collections.contains nums 20 -> io.show
    collections.contains nums 99 -> io.show
    [true, false] -> flags
    collections.contains flags false -> io.show
    ["halo", "flow", "kernel"] -> words
    collections.contains words "flow" -> io.show
    collections.contains words "rust" -> io.show
    collections.clear words -> no_words
    collections.contains no_words "flow" -> io.show

    // collections.flatten on nested lists
    [1] -> collections.clear -> empty_ints
    [[1, 2], empty_ints, [3, 4, 5]] -> nested
    collections.flatten nested -> flat
    collections.count flat -> io.show
    flat -> loop v
        v -> io.show
    [empty_ints, empty_ints] -> all_empty
    collections.flatten all_empty -> collections.count -> io.show
    [["a"], ["b", "c"]] -> nested_s
    collections.flatten nested_s -> loop s
        s -> io.show

    // O(1)-amortized list_add must stay strictly immutable across branching & remove_last
    [1] -> collections.clear -> empty_b
    collections.add empty_b 10 -> collections.add 20 -> b1
    collections.add b1 30 -> b_left
    collections.add b1 99 -> b_right
    collections.at b_left 2 | 0 -> io.show
    collections.at b_right 2 | 0 -> io.show
    collections.remove_last b_left -> b_short
    collections.add b_short 77 -> b_fork
    collections.at b_left 2 | 0 -> io.show
    collections.at b_fork 2 | 0 -> io.show
"#;
        let (exp_out, exp_err) = run_interp_and_vm_both(src);
        let (code, stdout, stderr, _size) = build_and_run_native("batch4", src);
        assert_eq!(code, 0, "stderr: {stderr}");
        assert_eq!(stdout, exp_out);
        assert_eq!(stderr, exp_err);
    }

    #[test]
    fn native_x64_compiles_compiler_fc_main_flow() {
        let src = fs::read_to_string("compiler_fc/main.flow").expect("read compiler_fc/main.flow");
        let module = parser::parse(&src).expect("parse compiler_fc/main.flow");
        let checked = compiler::check_module(module, Vec::new()).expect("check compiler_fc");
        let rust_self_flowc = compiler::compile(&checked, Backend::BytecodeV1)
            .expect("rust compile compiler_fc")
            .as_bytes()
            .expect("bytes")
            .to_vec();
        let mut ir_mod = ir::lower_project(&checked).expect("lower compiler_fc IR");
        ir::verify(&ir_mod).expect("verify compiler_fc IR");
        ir::optimize(&mut ir_mod).expect("optimize compiler_fc IR");

        let elf = native_x64::compile_elf64(&ir_mod).expect("compiler_fc native_x64 compile");
        println!("compiler_fc native ELF64: {} bytes", elf.len());

        // Verify W^X segments on the self-hosted native compiler binary.
        let phnum = u16::from_le_bytes(elf[56..58].try_into().expect("phnum"));
        assert_eq!(phnum, 2);
        let seg1_flags = u32::from_le_bytes(elf[68..72].try_into().expect("seg1 flags"));
        let seg2_flags = u32::from_le_bytes(elf[124..128].try_into().expect("seg2 flags"));
        assert_eq!(seg1_flags, 5, "code/rodata segment must be PF_R | PF_X");
        assert_eq!(seg2_flags, 6, ".bss segment must be PF_R | PF_W");

        let work_dir = unique_bin_path("selfhost_work");
        fs::create_dir_all(&work_dir).expect("mkdir selfhost work_dir");
        let bin = work_dir.join("flowc_native");
        let out_sample = work_dir.join("native_sample.flowc");
        let out_self = work_dir.join("native_self.flowc");
        fs::write(&bin, &elf).expect("write flowc_native");
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).expect("chmod +x");

        // 1. Sample program parity: native flowc_native vs Stage 1 (compiler_fc on VM) byte-for-byte,
        //    plus identical VM stdout vs the Rust compiler.
        let sample = "examples/phase1/11-task-summary.flow";
        let sample_src = fs::read_to_string(sample).expect("read sample");
        let sample_mod = parser::parse(&sample_src).expect("parse sample");
        let sample_checked = compiler::check_module(sample_mod, Vec::new()).expect("check sample");
        let rust_sample_flowc = compiler::compile(&sample_checked, Backend::BytecodeV1)
            .expect("rust compile sample")
            .as_bytes()
            .expect("bytes")
            .to_vec();

        let work_sample = work_dir.join("sample.flow");
        let work_compiler = work_dir.join("compiler_main.flow");
        fs::write(&work_sample, &sample_src).expect("copy sample");
        fs::write(&work_compiler, &src).expect("copy compiler_fc/main.flow");

        let stage1_sample_path = work_dir.join("stage1_sample.flowc");
        let decoded_stage0 = artifact::decode(&rust_self_flowc).expect("decode stage0 compiler_fc");
        let mut s1_out = Vec::new();
        let mut s1_err = Vec::new();
        vm::run(
            &decoded_stage0,
            Cursor::new(Vec::<u8>::new()),
            &mut s1_out,
            &mut s1_err,
            &work_dir,
            true,
            vec!["sample.flow".to_owned(), "stage1_sample.flowc".to_owned()],
            Vec::new(),
        )
        .expect("stage1 compile sample");
        let stage1_sample_flowc = fs::read(&stage1_sample_path).expect("read stage1 sample flowc");

        let out = Command::new(&bin)
            .args([&work_sample, &out_sample])
            .output()
            .expect("run flowc_native on sample");
        assert_eq!(
            out.status.code(),
            Some(0),
            "flowc_native sample failed: stdout={} stderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let native_sample_flowc = fs::read(&out_sample).expect("read native sample flowc");
        assert_eq!(
            native_sample_flowc, stage1_sample_flowc,
            "flowc_native sample .flowc must match Stage 1 compiler_fc byte-for-byte"
        );

        let decoded_rust_sample = artifact::decode(&rust_sample_flowc).expect("decode rust sample");
        let decoded_native_sample =
            artifact::decode(&native_sample_flowc).expect("decode native sample");
        let mut rust_vm_out = Vec::new();
        let mut rust_vm_err = Vec::new();
        vm::run(
            &decoded_rust_sample,
            Cursor::new(Vec::<u8>::new()),
            &mut rust_vm_out,
            &mut rust_vm_err,
            &work_dir,
            false,
            Vec::new(),
            Vec::new(),
        )
        .expect("run rust sample in VM");
        let mut native_vm_out = Vec::new();
        let mut native_vm_err = Vec::new();
        vm::run(
            &decoded_native_sample,
            Cursor::new(Vec::<u8>::new()),
            &mut native_vm_out,
            &mut native_vm_err,
            &work_dir,
            false,
            Vec::new(),
            Vec::new(),
        )
        .expect("run native-compiled sample in VM");
        assert_eq!(native_vm_out, rust_vm_out);
        assert_eq!(native_vm_err, rust_vm_err);
        println!(
            "flowc_native sample parity: {} bytes (exact match vs Stage 1 & identical VM stdout)",
            native_sample_flowc.len()
        );

        // 2. Self-hosting bootstrap milestone: standalone native flowc_native compiles
        //    compiler_fc/main.flow itself (5,212 lines, no VM step cap!), decodes cleanly,
        //    and the resulting Stage 2 .flowc compiles sample.flow byte-identically to Stage 1!
        let self_t0 = Instant::now();
        let self_out = Command::new(&bin)
            .args([&work_compiler, &out_self])
            .output()
            .expect("run flowc_native on compiler_fc/main.flow");
        let self_ms = self_t0.elapsed().as_millis();
        let self_stderr = String::from_utf8_lossy(&self_out.stderr);
        let self_stdout = String::from_utf8_lossy(&self_out.stdout);
        let native_self_flowc = fs::read(&out_self).unwrap_or_default();

        assert_eq!(
            self_out.status.code(),
            Some(0),
            "flowc_native self-compile failed: stdout={self_stdout} stderr={self_stderr}"
        );
        let decoded_stage2 =
            artifact::decode(&native_self_flowc).expect("decode stage2 self-compiled compiler_fc");
        let stage2_sample_path = work_dir.join("stage2_sample.flowc");
        let mut s2_out = Vec::new();
        let mut s2_err = Vec::new();
        vm::run(
            &decoded_stage2,
            Cursor::new(Vec::<u8>::new()),
            &mut s2_out,
            &mut s2_err,
            &work_dir,
            true,
            vec!["sample.flow".to_owned(), "stage2_sample.flowc".to_owned()],
            Vec::new(),
        )
        .expect("stage2 compile sample");
        let stage2_sample_flowc = fs::read(&stage2_sample_path).expect("read stage2 sample flowc");
        let _ = fs::remove_dir_all(&work_dir);

        assert_eq!(
            stage2_sample_flowc, stage1_sample_flowc,
            "stage2 (native-compiled compiler_fc) sample .flowc must match stage1 byte-for-byte"
        );
        println!(
            "flowc_native SELF-COMPILE: {} bytes in {} ms (Stage 2 -> sample BYTE-IDENTICAL to Stage 1!)",
            native_self_flowc.len(),
            self_ms
        );
    }

    #[test]
    fn native_x64_fase7b_pure_flowcode_elf64_emitter_zero_rust_pipeline() {
        let work_dir = unique_bin_path("fase7b_work");
        fs::create_dir_all(&work_dir).expect("mkdir fase7b work_dir");

        // 1. Build standalone native `flowc_native` (from compiler_fc/main.flow).
        let fc_src =
            fs::read_to_string("compiler_fc/main.flow").expect("read compiler_fc/main.flow");
        let fc_mod = parser::parse(&fc_src).expect("parse compiler_fc/main.flow");
        let fc_chk =
            compiler::check_module(fc_mod, Vec::new()).expect("check compiler_fc/main.flow");
        let mut fc_ir = ir::lower_project(&fc_chk).expect("lower compiler_fc/main.flow");
        ir::verify(&fc_ir).expect("verify compiler_fc/main.flow");
        ir::optimize(&mut fc_ir).expect("optimize compiler_fc/main.flow");
        let fc_elf = native_x64::compile_elf64(&fc_ir).expect("compile flowc_native");
        let flowc_bin = work_dir.join("flowc_native");
        fs::write(&flowc_bin, &fc_elf).expect("write flowc_native");
        fs::set_permissions(&flowc_bin, fs::Permissions::from_mode(0o755))
            .expect("chmod flowc_native");

        // 2. Build standalone native `flow_emit_x64` (from compiler_fc/native_x64.flow).
        let em_src = fs::read_to_string("compiler_fc/native_x64.flow")
            .expect("read compiler_fc/native_x64.flow");
        let em_mod = parser::parse(&em_src).expect("parse compiler_fc/native_x64.flow");
        let em_chk =
            compiler::check_module(em_mod, Vec::new()).expect("check compiler_fc/native_x64.flow");
        let mut em_ir = ir::lower_project(&em_chk).expect("lower compiler_fc/native_x64.flow");
        ir::verify(&em_ir).expect("verify compiler_fc/native_x64.flow");
        ir::optimize(&mut em_ir).expect("optimize compiler_fc/native_x64.flow");
        let em_elf = native_x64::compile_elf64(&em_ir).expect("compile flow_emit_x64");
        let emit_bin = work_dir.join("flow_emit_x64");
        fs::write(&emit_bin, &em_elf).expect("write flow_emit_x64");
        fs::set_permissions(&emit_bin, fs::Permissions::from_mode(0o755))
            .expect("chmod flow_emit_x64");
        println!("flow_emit_x64 native ELF64: {} bytes", em_elf.len());

        // 3. Zero-Rust pipeline: app.flow -> flowc_native -> app.flowc -> flow_emit_x64 -> app ELF64
        let app_src = r#"
use io
use text
use math

@fib n:int
    n <= 1
        yes ->
            n -> back
        no ->
            n - 1 -> a
            n - 2 -> b
            a -> fib -> fa
            b -> fib -> fb
            fa + fb -> back

@main
    "Halo Fase 7B" -> greet
    greet -> io.show
    "fib(10)=" -> io.write
    10 -> fib -> io.show
    0 - 42 -> io.show
    true -> io.show
    false -> io.show
    greet == "Halo Fase 7B" -> io.show
    greet != "Lain" -> io.show
    greet -> text.byte_length -> io.show
    "" -> text.is_empty -> io.show
    greet -> text.is_empty -> io.show
    17 / 5 -> io.show
    17 % 5 -> io.show
    0 - 1 -> neg1
    10 != 20 -> io.show
    10 == 20 -> io.show
    true and false -> io.show
    true or false -> io.show
    15 -> math.bit_xor 6 -> io.show
    15 -> math.bit_and 6 -> io.show
    neg1 -> math.shr_u 60 -> io.show
    9223372036854775807 -> math.wrapping_mul 2 -> io.show
    0 -> set total
    0 -> set outer
    loop 4
        outer + 1 -> outer
        0 -> set inner
        loop 3
            inner + 1 -> inner
            inner == 2
                yes ->
                    next
            outer * 10 -> o10
            total + o10 + inner -> total
        outer == 3
            yes ->
                stop
    total -> io.show
    "stderr-7b" -> io.show_error
"#;
        let (exp_out, exp_err) = run_interp_and_vm_both(app_src);

        let app_flow = work_dir.join("app.flow");
        let app_flowc = work_dir.join("app.flowc");
        let app_elf_path = work_dir.join("app");
        fs::write(&app_flow, app_src).expect("write app.flow");

        let c_out = Command::new(&flowc_bin)
            .args([&app_flow, &app_flowc])
            .output()
            .expect("run flowc_native on app.flow");
        assert_eq!(
            c_out.status.code(),
            Some(0),
            "flowc_native failed: stdout={} stderr={}",
            String::from_utf8_lossy(&c_out.stdout),
            String::from_utf8_lossy(&c_out.stderr)
        );

        let e_out = Command::new(&emit_bin)
            .args([&app_flowc, &app_elf_path])
            .output()
            .expect("run flow_emit_x64 on app.flowc");
        assert_eq!(
            e_out.status.code(),
            Some(0),
            "flow_emit_x64 failed: stdout={} stderr={}",
            String::from_utf8_lossy(&e_out.stdout),
            String::from_utf8_lossy(&e_out.stderr)
        );

        let app_elf = fs::read(&app_elf_path).expect("read emitted app ELF64");
        assert_eq!(&app_elf[..4], b"\x7fELF");
        let phnum = u16::from_le_bytes(app_elf[56..58].try_into().expect("phnum"));
        assert_eq!(phnum, 2);
        let seg1_flags = u32::from_le_bytes(app_elf[68..72].try_into().expect("seg1 flags"));
        let seg2_flags = u32::from_le_bytes(app_elf[124..128].try_into().expect("seg2 flags"));
        assert_eq!(seg1_flags, 5, "code/rodata segment must be PF_R | PF_X");
        assert_eq!(seg2_flags, 6, ".bss segment must be PF_R | PF_W");
        fs::set_permissions(&app_elf_path, fs::Permissions::from_mode(0o755)).expect("chmod app");

        let run_out = Command::new(&app_elf_path)
            .output()
            .expect("execute pure-FlowCode emitted ELF64");
        assert_eq!(
            run_out.status.code(),
            Some(0),
            "app failed: stdout={} stderr={}",
            String::from_utf8_lossy(&run_out.stdout),
            String::from_utf8_lossy(&run_out.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&run_out.stdout), exp_out);
        assert_eq!(String::from_utf8_lossy(&run_out.stderr), exp_err);
        println!(
            "fase7b zero-Rust emitted app ELF64: {} bytes (exact stdout/stderr parity vs interp & VM!)",
            app_elf.len()
        );

        // 4. Verify runtime division-by-zero check in pure-FlowCode emitted binary.
        let div0_src =
            "use io\n@boom x:int y:int\n    x / y -> back\n@main\n    10 -> boom 0 -> io.show\n";
        let div0_flow = work_dir.join("div0.flow");
        let div0_flowc = work_dir.join("div0.flowc");
        let div0_elf = work_dir.join("div0");
        fs::write(&div0_flow, div0_src).expect("write div0.flow");
        let dc = Command::new(&flowc_bin)
            .args([&div0_flow, &div0_flowc])
            .output()
            .expect("compile div0.flow");
        assert_eq!(dc.status.code(), Some(0));
        let de = Command::new(&emit_bin)
            .args([&div0_flowc, &div0_elf])
            .output()
            .expect("emit div0 ELF64");
        assert_eq!(
            de.status.code(),
            Some(0),
            "emit div0 failed: stderr={}",
            String::from_utf8_lossy(&de.stderr)
        );
        fs::set_permissions(&div0_elf, fs::Permissions::from_mode(0o755)).expect("chmod div0");
        let dr = Command::new(&div0_elf).output().expect("run div0");
        assert_eq!(dr.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&dr.stderr).contains("division by zero"),
            "unexpected div0 stderr: {}",
            String::from_utf8_lossy(&dr.stderr)
        );

        let _ = fs::remove_dir_all(&work_dir);
    }

    #[test]
    fn native_x64_fase7b_slice2_structs_lists_options_format_zero_rust() {
        let work_dir = unique_bin_path("fase7b_slice2_work");
        fs::create_dir_all(&work_dir).expect("mkdir fase7b_slice2 work_dir");

        // 1. Build standalone native `flowc_native` and `flow_emit_x64`.
        let fc_src =
            fs::read_to_string("compiler_fc/main.flow").expect("read compiler_fc/main.flow");
        let fc_mod = parser::parse(&fc_src).expect("parse compiler_fc/main.flow");
        let fc_chk =
            compiler::check_module(fc_mod, Vec::new()).expect("check compiler_fc/main.flow");
        let mut fc_ir = ir::lower_project(&fc_chk).expect("lower compiler_fc/main.flow");
        ir::verify(&fc_ir).expect("verify compiler_fc/main.flow");
        ir::optimize(&mut fc_ir).expect("optimize compiler_fc/main.flow");
        let fc_elf = native_x64::compile_elf64(&fc_ir).expect("compile flowc_native");
        let flowc_bin = work_dir.join("flowc_native");
        fs::write(&flowc_bin, &fc_elf).expect("write flowc_native");
        fs::set_permissions(&flowc_bin, fs::Permissions::from_mode(0o755))
            .expect("chmod flowc_native");

        let em_src = fs::read_to_string("compiler_fc/native_x64.flow")
            .expect("read compiler_fc/native_x64.flow");
        let em_mod = parser::parse(&em_src).expect("parse compiler_fc/native_x64.flow");
        let em_chk =
            compiler::check_module(em_mod, Vec::new()).expect("check compiler_fc/native_x64.flow");
        let mut em_ir = ir::lower_project(&em_chk).expect("lower compiler_fc/native_x64.flow");
        ir::verify(&em_ir).expect("verify compiler_fc/native_x64.flow");
        ir::optimize(&mut em_ir).expect("optimize compiler_fc/native_x64.flow");
        let em_elf = native_x64::compile_elf64(&em_ir).expect("compile flow_emit_x64");
        let emit_bin = work_dir.join("flow_emit_x64");
        fs::write(&emit_bin, &em_elf).expect("write flow_emit_x64");
        fs::set_permissions(&emit_bin, fs::Permissions::from_mode(0o755))
            .expect("chmod flow_emit_x64");

        // Helper: compile & run through 100% zero-Rust pipeline (flowc_native -> flow_emit_x64 -> ELF64)
        let run_zero_rust = |name: &str, src: &str| -> (i32, String, String, usize) {
            let f_src = work_dir.join(format!("{name}.flow"));
            let f_bc = work_dir.join(format!("{name}.flowc"));
            let f_elf = work_dir.join(name);
            fs::write(&f_src, src).expect("write .flow");
            let c_out = Command::new(&flowc_bin)
                .args([&f_src, &f_bc])
                .output()
                .expect("run flowc_native");
            assert_eq!(
                c_out.status.code(),
                Some(0),
                "{name} flowc_native failed: stdout={} stderr={}",
                String::from_utf8_lossy(&c_out.stdout),
                String::from_utf8_lossy(&c_out.stderr)
            );
            let e_out = Command::new(&emit_bin)
                .args([&f_bc, &f_elf])
                .output()
                .expect("run flow_emit_x64");
            assert_eq!(
                e_out.status.code(),
                Some(0),
                "{name} flow_emit_x64 failed: stdout={} stderr={}",
                String::from_utf8_lossy(&e_out.stdout),
                String::from_utf8_lossy(&e_out.stderr)
            );
            let elf = fs::read(&f_elf).expect("read emitted ELF64");
            assert_eq!(&elf[..4], b"\x7fELF");
            let phnum = u16::from_le_bytes(elf[56..58].try_into().expect("phnum"));
            assert_eq!(phnum, 2);
            let seg1_flags = u32::from_le_bytes(elf[68..72].try_into().expect("seg1 flags"));
            let seg2_flags = u32::from_le_bytes(elf[124..128].try_into().expect("seg2 flags"));
            assert_eq!(seg1_flags, 5, "code/rodata must be PF_R|PF_X");
            assert_eq!(seg2_flags, 6, ".bss must be PF_R|PF_W");
            fs::set_permissions(&f_elf, fs::Permissions::from_mode(0o755)).expect("chmod elf");
            let r_out = Command::new(&f_elf).output().expect("run emitted ELF64");
            (
                r_out.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&r_out.stdout).into_owned(),
                String::from_utf8_lossy(&r_out.stderr).into_owned(),
                elf.len(),
            )
        };

        // 2. Real non-trivial program: examples/phase1/11-task-summary.flow (100% zero-Rust!)
        let task_src = fs::read_to_string("examples/phase1/11-task-summary.flow")
            .expect("read examples/phase1/11-task-summary.flow");
        let (task_exp_out, task_exp_err) = run_interp_and_vm_both(&task_src);
        let (tc, t_out, t_err, t_len) = run_zero_rust("task_summary", &task_src);
        assert_eq!(tc, 0, "11-task-summary.flow failed: stderr={t_err}");
        assert_eq!(t_out, task_exp_out);
        assert_eq!(t_err, task_exp_err);
        println!(
            "fase7b slice2 11-task-summary.flow ZERO-RUST ELF64: {} bytes (exact parity!)",
            t_len
        );

        // 3. Full Slice 2 feature test: structs, lists (immutability & growth > 8),
        //    loop each + stop/next, Option/Result, text.append, convert.to_str, FormatString.
        let feat_src = r#"
use io
use collections
use text
use convert
use option

#Item
    val:int

@sum_items items:list<#Item>
    0 -> set acc
    items -> loop it
        it.val == 99
            yes ->
                stop
        it.val == 2
            yes ->
                next
        acc + it.val -> acc
    acc -> back

@main
    [Item 10, Item 2, Item 5, Item 99, Item 100] -> items
    items -> sum_items -> total
    total -> io.show
    items -> collections.count -> io.show

    // List add (>8 elements triggers arena resize) & strict immutability across branching
    [1] -> collections.clear -> empty_l
    empty_l -> collections.add 10 -> collections.add 20 -> l2
    l2 -> collections.add 30 -> l_left
    l2 -> collections.add 99 -> l_right
    l_left -> collections.at 2 | 0 -> io.show
    l_right -> collections.at 2 | 0 -> io.show
    l_left -> collections.remove_last -> l_short
    l_short -> collections.add 77 -> l_fork
    l_left -> collections.at 2 | 0 -> io.show
    l_fork -> collections.at 2 | 0 -> io.show
    l_left -> collections.last | 0 -> io.show
    empty_l -> collections.last -> option.is_none -> io.show
    empty_l -> collections.last -> option.is_some -> io.show
    l_left -> collections.at 1 -> option.is_some -> io.show
    l_left -> collections.at 1 -> option.unwrap -> io.show
    l_left -> collections.at 9 -> option.is_none -> io.show
    empty_l -> collections.remove_last -> collections.count -> io.show
    0 -> set idx
    empty_l -> set big
    loop 12
        idx + 1 -> idx
        big -> collections.add idx -> big
    big -> collections.count -> io.show
    big -> collections.last | 0 -> io.show

    // loop each over empty list
    0 -> set ecnt
    empty_l -> loop x
        ecnt + x -> ecnt
    ecnt -> io.show

    // text.append + convert.to_str (int, neg int, bool, string) + FormatString
    0 - 42 -> neg42
    true -> flag_t
    false -> flag_f
    "ok" -> lbl
    neg42 -> convert.to_str -> neg_s
    flag_t -> convert.to_str -> ft_s
    flag_f -> convert.to_str -> ff_s
    "val=" -> text.append neg_s -> text.append ",t=" -> text.append ft_s -> text.append ",f=" -> text.append ff_s -> io.show
    "total={total} lbl={lbl} ok={flag_t}" -> io.show
"#;
        let (feat_exp_out, feat_exp_err) = run_interp_and_vm_both(feat_src);
        let (fc, f_out, f_err, f_len) = run_zero_rust("slice2_features", feat_src);
        assert_eq!(fc, 0, "slice2_features failed: stderr={f_err}");
        assert_eq!(f_out, feat_exp_out);
        assert_eq!(f_err, feat_exp_err);
        println!(
            "fase7b slice2 features ZERO-RUST ELF64: {} bytes (exact parity!)",
            f_len
        );

        // 4. Runtime trap: option.unwrap on None exits 1 with message on stderr.
        let trap_src = "use io\nuse collections\nuse option\n@main\n    [] -> collections.at 0 -> option.unwrap -> io.show\n";
        let (tr_c, _tr_out, tr_err, _tr_len) = run_zero_rust("slice2_trap", trap_src);
        assert_eq!(tr_c, 1);
        assert!(
            tr_err.contains("unwrap on None/Err"),
            "unexpected unwrap trap stderr: {tr_err}"
        );

        let _ = fs::remove_dir_all(&work_dir);
    }

    #[test]
    fn native_x64_fase7b_slice3_maps_text_convert_lists_zero_rust() {
        let work_dir = unique_bin_path("fase7b_slice3_work");
        fs::create_dir_all(&work_dir).expect("mkdir fase7b_slice3 work_dir");

        // 1. Build standalone native `flowc_native` and `flow_emit_x64`.
        let fc_src =
            fs::read_to_string("compiler_fc/main.flow").expect("read compiler_fc/main.flow");
        let fc_mod = parser::parse(&fc_src).expect("parse compiler_fc/main.flow");
        let fc_chk =
            compiler::check_module(fc_mod, Vec::new()).expect("check compiler_fc/main.flow");
        let mut fc_ir = ir::lower_project(&fc_chk).expect("lower compiler_fc/main.flow");
        ir::verify(&fc_ir).expect("verify compiler_fc/main.flow");
        ir::optimize(&mut fc_ir).expect("optimize compiler_fc/main.flow");
        let fc_elf = native_x64::compile_elf64(&fc_ir).expect("compile flowc_native");
        let flowc_bin = work_dir.join("flowc_native");
        fs::write(&flowc_bin, &fc_elf).expect("write flowc_native");
        fs::set_permissions(&flowc_bin, fs::Permissions::from_mode(0o755))
            .expect("chmod flowc_native");

        let em_src = fs::read_to_string("compiler_fc/native_x64.flow")
            .expect("read compiler_fc/native_x64.flow");
        let em_mod = parser::parse(&em_src).expect("parse compiler_fc/native_x64.flow");
        let em_chk =
            compiler::check_module(em_mod, Vec::new()).expect("check compiler_fc/native_x64.flow");
        let mut em_ir = ir::lower_project(&em_chk).expect("lower compiler_fc/native_x64.flow");
        ir::verify(&em_ir).expect("verify compiler_fc/native_x64.flow");
        ir::optimize(&mut em_ir).expect("optimize compiler_fc/native_x64.flow");
        let em_elf = native_x64::compile_elf64(&em_ir).expect("compile flow_emit_x64");
        let emit_bin = work_dir.join("flow_emit_x64");
        fs::write(&emit_bin, &em_elf).expect("write flow_emit_x64");
        fs::set_permissions(&emit_bin, fs::Permissions::from_mode(0o755))
            .expect("chmod flow_emit_x64");
        println!("flow_emit_x64 slice3 native ELF64: {} bytes", em_elf.len());

        let run_zero_rust = |name: &str, src: &str| -> (i32, String, String, usize) {
            let f_src = work_dir.join(format!("{name}.flow"));
            let f_bc = work_dir.join(format!("{name}.flowc"));
            let f_elf = work_dir.join(name);
            fs::write(&f_src, src).expect("write .flow");
            let c_out = Command::new(&flowc_bin)
                .args([&f_src, &f_bc])
                .output()
                .expect("run flowc_native");
            assert_eq!(
                c_out.status.code(),
                Some(0),
                "{name} flowc_native failed: stdout={} stderr={}",
                String::from_utf8_lossy(&c_out.stdout),
                String::from_utf8_lossy(&c_out.stderr)
            );
            let e_out = Command::new(&emit_bin)
                .args([&f_bc, &f_elf])
                .output()
                .expect("run flow_emit_x64");
            assert_eq!(
                e_out.status.code(),
                Some(0),
                "{name} flow_emit_x64 failed: stdout={} stderr={}",
                String::from_utf8_lossy(&e_out.stdout),
                String::from_utf8_lossy(&e_out.stderr)
            );
            let elf = fs::read(&f_elf).expect("read emitted ELF64");
            assert_eq!(&elf[..4], b"\x7fELF");
            let phnum = u16::from_le_bytes(elf[56..58].try_into().expect("phnum"));
            assert_eq!(phnum, 2);
            let seg1_flags = u32::from_le_bytes(elf[68..72].try_into().expect("seg1 flags"));
            let seg2_flags = u32::from_le_bytes(elf[124..128].try_into().expect("seg2 flags"));
            assert_eq!(seg1_flags, 5, "code/rodata must be PF_R|PF_X");
            assert_eq!(seg2_flags, 6, ".bss must be PF_R|PF_W");
            fs::set_permissions(&f_elf, fs::Permissions::from_mode(0o755)).expect("chmod elf");
            let r_out = Command::new(&f_elf).output().expect("run emitted ELF64");
            (
                r_out.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&r_out.stdout).into_owned(),
                String::from_utf8_lossy(&r_out.stderr).into_owned(),
                elf.len(),
            )
        };

        // 2. Zero-Rust Slice 3 feature suite: maps, list extras, text helpers, convert.to_int
        let feat_src = r#"
use io
use collections
use text
use convert
use option
use result

@main
    // Maps: map_new, put (insert + overwrite + strict immutability), get, get_or, contains_key, count, clear
    collections.map_new -> collections.put "beta" 20 -> collections.put "alpha" 10 -> m1
    m1 -> collections.put "gamma" 30 -> m2
    m2 -> collections.put "alpha" 99 -> m3
    m1 -> collections.count -> io.show
    m2 -> collections.count -> io.show
    m3 -> collections.count -> io.show
    m1 -> collections.get "alpha" | 0 -> io.show
    m3 -> collections.get "alpha" | 0 -> io.show
    m1 -> collections.get "missing" -> option.is_none -> io.show
    m2 -> collections.get_or "beta" 0 -> io.show
    m2 -> collections.get_or "nope" 77 -> io.show
    m2 -> collections.contains_key "gamma" -> io.show
    m1 -> collections.contains_key "gamma" -> io.show
    m3 -> collections.clear -> collections.count -> io.show

    // List extras: extend, flatten (int & string), contains (int, bool, string)
    [1, 2] -> collections.extend [3, 4] -> lext
    lext -> collections.count -> io.show
    lext -> collections.at 3 | 0 -> io.show
    [1] -> collections.clear -> empty_i
    [[1, 2], empty_i, [3, 4, 5]] -> collections.flatten -> flat_i
    flat_i -> collections.count -> io.show
    flat_i -> collections.last | 0 -> io.show
    [["hi", "ok"], ["go"]] -> collections.flatten -> flat_s
    flat_s -> collections.count -> io.show
    flat_s -> collections.at 1 | "" -> io.show
    flat_s -> collections.contains "ok" -> io.show
    flat_s -> collections.contains "no" -> io.show
    [10, 20, 30] -> collections.contains 20 -> io.show
    [10, 20, 30] -> collections.contains 25 -> io.show
    [true, true] -> collections.contains false -> io.show

    // Text helpers: starts_with, ends_with, contains, find, trim, bytes, remove_last, remove, split, replace
    "  halo dunia  " -> text.trim -> trimmed
    trimmed -> io.show
    trimmed -> text.starts_with "halo" -> io.show
    trimmed -> text.starts_with "dunia" -> io.show
    trimmed -> text.ends_with "dunia" -> io.show
    trimmed -> text.ends_with "halo" -> io.show
    trimmed -> text.contains "lo du" -> io.show
    trimmed -> text.contains "xyz" -> io.show
    trimmed -> text.find "dunia" | 999 -> io.show
    trimmed -> text.find "xyz" -> option.is_none -> io.show
    trimmed -> text.find "" | 999 -> io.show
    "abé" -> text.bytes -> b_list
    b_list -> collections.count -> io.show
    b_list -> collections.at 0 | 0 -> io.show
    "abé" -> text.remove_last -> io.show
    "abc" -> text.remove_last -> io.show
    "abé" -> text.remove 1 -> result.unwrap -> io.show
    "aéx" -> text.remove 1 -> result.unwrap -> io.show
    "ab" -> text.remove 5 -> result.is_err -> io.show
    0 - 1 -> neg1
    "ab" -> text.remove neg1 -> result.is_err -> io.show
    "a,b,c" -> text.split "," -> parts
    parts -> collections.count -> io.show
    parts -> collections.at 1 | "" -> io.show
    "aéb" -> text.split "" -> chars
    chars -> collections.count -> io.show
    chars -> collections.at 1 | "" -> io.show
    "foo bar foo" -> text.replace "foo" "baz" -> io.show
    "keep" -> text.replace "" "X" -> io.show

    // convert.to_int: positive, negative, +, i64::MAX, i64::MIN, overflow, empty, non-digit
    "42" -> convert.to_int -> result.unwrap -> io.show
    "-17" -> convert.to_int -> result.unwrap -> io.show
    "+9" -> convert.to_int -> result.unwrap -> io.show
    "9223372036854775807" -> convert.to_int -> result.unwrap -> io.show
    "-9223372036854775808" -> convert.to_int -> result.unwrap -> io.show
    "9223372036854775808" -> convert.to_int -> result.is_err -> io.show
    "" -> convert.to_int -> result.is_err -> io.show
    "12x" -> convert.to_int -> result.is_err -> io.show
"#;
        let (exp_out, exp_err) = run_interp_and_vm_both(feat_src);
        let (fc, f_out, f_err, f_len) = run_zero_rust("slice3_features", feat_src);
        assert_eq!(fc, 0, "slice3_features failed: stderr={f_err}");
        assert_eq!(f_out, exp_out);
        assert_eq!(f_err, exp_err);
        println!(
            "fase7b slice3 features ZERO-RUST ELF64: {} bytes (exact parity!)",
            f_len
        );

        // 3. Test MakeMap opcode (6) through the zero-Rust pipeline (flowc_native -> flow_emit_x64 -> ELF64)
        let mm_src = r#"
use io
use collections
use option
@main
    ["b": 2, "a": 1, "c": 3] -> m
    m -> collections.count -> io.show
    m -> collections.get "a" | 0 -> io.show
    m -> collections.get "b" | 0 -> io.show
    m -> collections.get_or "c" 0 -> io.show
    m -> collections.contains_key "z" -> io.show
"#;
        let (mm_exp_out, mm_exp_err) = run_interp_and_vm_both(mm_src);
        let (mm_c, mm_out, mm_err, mm_len) = run_zero_rust("makemap", mm_src);
        assert_eq!(mm_c, 0, "makemap failed: stderr={mm_err}");
        assert_eq!(mm_out, mm_exp_out);
        assert_eq!(mm_err, mm_exp_err);
        println!(
            "fase7b slice3 MakeMap ZERO-RUST ELF64: {} bytes (exact parity!)",
            mm_len
        );

        let _ = fs::remove_dir_all(&work_dir);
    }

    #[test]
    fn native_x64_fase7b_slice4_sys_args_fs_zero_rust() {
        let work_dir =
            std::env::temp_dir().join(format!("flowcode_fase7b_slice4_{}", std::process::id()));
        let _ = fs::remove_dir_all(&work_dir);
        fs::create_dir_all(&work_dir).expect("create work dir");

        // Build Stage 1 native binaries once via Rust
        let fc_src =
            fs::read_to_string("compiler_fc/main.flow").expect("read compiler_fc/main.flow");
        let fc_mod = parser::parse(&fc_src).expect("parse compiler_fc/main.flow");
        let fc_chk =
            compiler::check_module(fc_mod, Vec::new()).expect("check compiler_fc/main.flow");
        let mut fc_ir = ir::lower_project(&fc_chk).expect("lower compiler_fc/main.flow");
        ir::verify(&fc_ir).expect("verify compiler_fc/main.flow");
        ir::optimize(&mut fc_ir).expect("optimize compiler_fc/main.flow");
        let fc_elf = native_x64::compile_elf64(&fc_ir).expect("compile compiler_fc/main.flow");
        let flowc_bin = work_dir.join("flowc_native");
        fs::write(&flowc_bin, &fc_elf).expect("write flowc_native");
        fs::set_permissions(&flowc_bin, fs::Permissions::from_mode(0o755)).expect("chmod");

        let emit_src = fs::read_to_string("compiler_fc/native_x64.flow")
            .expect("read compiler_fc/native_x64.flow");
        let emit_mod = parser::parse(&emit_src).expect("parse compiler_fc/native_x64.flow");
        let emit_chk = compiler::check_module(emit_mod, Vec::new())
            .expect("check compiler_fc/native_x64.flow");
        let mut emit_ir = ir::lower_project(&emit_chk).expect("lower compiler_fc/native_x64.flow");
        ir::verify(&emit_ir).expect("verify compiler_fc/native_x64.flow");
        ir::optimize(&mut emit_ir).expect("optimize compiler_fc/native_x64.flow");
        let emit_elf =
            native_x64::compile_elf64(&emit_ir).expect("compile compiler_fc/native_x64.flow");
        let emit_bin = work_dir.join("flow_emit_x64");
        fs::write(&emit_bin, &emit_elf).expect("write flow_emit_x64");
        fs::set_permissions(&emit_bin, fs::Permissions::from_mode(0o755)).expect("chmod");

        let s4_src = r#"
use io
use sys
use fs
use collections
use option
use result

@main
    sys.args -> args
    args -> collections.count -> io.show
    args -> collections.at 0 | "" -> path_txt
    args -> collections.at 1 | "" -> path_bin
    args -> collections.at 2 | "" -> msg

    msg -> fs.write path_txt -> wres
    wres -> result.is_ok -> io.show
    path_txt -> fs.read -> rres
    rres -> result.is_ok -> io.show
    rres -> result.unwrap -> io.show

    [0, 65, 127, 255] -> raw_bytes
    raw_bytes -> fs.write_bytes path_bin -> wbres
    wbres -> result.is_ok -> io.show
    path_bin -> fs.read_bytes -> rbres
    rbres -> result.is_ok -> io.show
    rbres -> result.unwrap -> read_b
    read_b -> collections.count -> io.show
    read_b -> collections.at 0 | 99 -> io.show
    read_b -> collections.at 3 | 99 -> io.show

    [300] -> bad_bytes
    bad_bytes -> fs.write_bytes path_bin -> bad_res
    bad_res -> result.is_err -> io.show

    "/nonexistent_flowcode_s4_path" -> fs.read -> miss_res
    miss_res -> result.is_err -> io.show
"#;

        let f_src = work_dir.join("slice4.flow");
        let f_bc = work_dir.join("slice4.flowc");
        let f_elf = work_dir.join("slice4");
        fs::write(&f_src, s4_src).expect("write slice4.flow");

        let c_out = Command::new(&flowc_bin)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .args([&f_src, &f_bc])
            .output()
            .expect("run flowc_native");
        assert_eq!(
            c_out.status.code(),
            Some(0),
            "flowc_native failed: stderr={}",
            String::from_utf8_lossy(&c_out.stderr)
        );

        let e_out = Command::new(&emit_bin)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .args([&f_bc, &f_elf])
            .output()
            .expect("run flow_emit_x64");
        assert_eq!(
            e_out.status.code(),
            Some(0),
            "flow_emit_x64 failed: stderr={}",
            String::from_utf8_lossy(&e_out.stderr)
        );

        let elf = fs::read(&f_elf).expect("read slice4 elf");
        assert_eq!(&elf[..4], b"\x7fELF");
        fs::set_permissions(&f_elf, fs::Permissions::from_mode(0o755)).expect("chmod slice4");

        let p_txt = work_dir.join("out.txt");
        let p_bin = work_dir.join("out.bin");
        let r_out = Command::new(&f_elf)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .args([
                p_txt.to_str().expect("txt path"),
                p_bin.to_str().expect("bin path"),
                "halo-slice4",
            ])
            .output()
            .expect("run slice4");
        assert_eq!(
            r_out.status.code(),
            Some(0),
            "slice4 failed: stderr={}",
            String::from_utf8_lossy(&r_out.stderr)
        );
        let stdout = String::from_utf8_lossy(&r_out.stdout);
        assert_eq!(
            stdout,
            "3\ntrue\ntrue\nhalo-slice4\ntrue\ntrue\n4\n0\n255\ntrue\ntrue\n"
        );
        assert_eq!(fs::read_to_string(&p_txt).expect("read txt"), "halo-slice4");
        assert_eq!(fs::read(&p_bin).expect("read bin"), vec![0, 65, 127, 255]);
        println!(
            "fase7b slice4 sys.args + fs ZERO-RUST ELF64: {} bytes (exact parity!)",
            elf.len()
        );
        let _ = fs::remove_dir_all(&work_dir);
    }

    #[test]
    fn native_x64_fase7c_native_fixed_point_zero_rust() {
        let work_dir = unique_bin_path("fase7c_bootstrap");
        let _ = fs::remove_dir_all(&work_dir);
        fs::create_dir_all(&work_dir).expect("create bootstrap work_dir");

        // Build Stage 1 native binaries once via Rust
        let build_stage1 = |src_path: &str, out_name: &str| -> PathBuf {
            let src = fs::read_to_string(src_path).expect("read source");
            let m = parser::parse(&src).expect("parse");
            let chk = compiler::check_module(m, Vec::new()).expect("check");
            let mut ir_m = ir::lower_project(&chk).expect("lower");
            ir::verify(&ir_m).expect("verify");
            ir::optimize(&mut ir_m).expect("optimize");
            let elf = native_x64::compile_elf64(&ir_m).expect("compile_elf64");
            let bin = work_dir.join(out_name);
            fs::write(&bin, &elf).expect("write stage1 bin");
            fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).expect("chmod stage1");
            bin
        };

        let flowc_1 = build_stage1("compiler_fc/main.flow", "flowc_native_1");
        let emit_1 = build_stage1("compiler_fc/native_x64.flow", "flow_emit_x64_1");

        let run_clean = |bin: &PathBuf, args: &[&str], label: &str| {
            let t0 = std::time::Instant::now();
            let out = Command::new(bin)
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .args(args)
                .output()
                .expect(label);
            let ms = t0.elapsed().as_millis();
            assert_eq!(
                out.status.code(),
                Some(0),
                "{label} failed ({ms} ms): stdout={} stderr={}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            println!(
                "{label}: OK in {ms} ms ({})",
                String::from_utf8_lossy(&out.stdout).trim()
            );
        };

        let main_2_bc = work_dir.join("main_2.flowc");
        let emit_2_bc = work_dir.join("emit_2.flowc");
        let flowc_2 = work_dir.join("flowc_native_2");
        let emit_2 = work_dir.join("flow_emit_x64_2");

        // Stage 1 -> Stage 2 (ZERO Rust in env!)
        run_clean(
            &flowc_1,
            &["compiler_fc/main.flow", main_2_bc.to_str().expect("p")],
            "stage1 flowc -> main_2.flowc",
        );
        run_clean(
            &emit_1,
            &[main_2_bc.to_str().expect("p"), flowc_2.to_str().expect("p")],
            "stage1 emit -> flowc_native_2",
        );
        fs::set_permissions(&flowc_2, fs::Permissions::from_mode(0o755)).expect("chmod flowc_2");

        run_clean(
            &flowc_1,
            &[
                "compiler_fc/native_x64.flow",
                emit_2_bc.to_str().expect("p"),
            ],
            "stage1 flowc -> emit_2.flowc",
        );
        run_clean(
            &emit_1,
            &[emit_2_bc.to_str().expect("p"), emit_2.to_str().expect("p")],
            "stage1 emit -> flow_emit_x64_2",
        );
        fs::set_permissions(&emit_2, fs::Permissions::from_mode(0o755)).expect("chmod emit_2");

        let main_3_bc = work_dir.join("main_3.flowc");
        let emit_3_bc = work_dir.join("emit_3.flowc");
        let flowc_3 = work_dir.join("flowc_native_3");
        let emit_3 = work_dir.join("flow_emit_x64_3");

        // Stage 2 -> Stage 3 (100% self-hosted native, ZERO Rust!)
        run_clean(
            &flowc_2,
            &["compiler_fc/main.flow", main_3_bc.to_str().expect("p")],
            "stage2 flowc -> main_3.flowc",
        );
        run_clean(
            &emit_2,
            &[main_3_bc.to_str().expect("p"), flowc_3.to_str().expect("p")],
            "stage2 emit -> flowc_native_3",
        );
        fs::set_permissions(&flowc_3, fs::Permissions::from_mode(0o755)).expect("chmod flowc_3");

        run_clean(
            &flowc_2,
            &[
                "compiler_fc/native_x64.flow",
                emit_3_bc.to_str().expect("p"),
            ],
            "stage2 flowc -> emit_3.flowc",
        );
        run_clean(
            &emit_2,
            &[emit_3_bc.to_str().expect("p"), emit_3.to_str().expect("p")],
            "stage2 emit -> flow_emit_x64_3",
        );
        fs::set_permissions(&emit_3, fs::Permissions::from_mode(0o755)).expect("chmod emit_3");

        assert_eq!(
            fs::read(&main_2_bc).expect("read main_2"),
            fs::read(&main_3_bc).expect("read main_3"),
            "main.flowc Stage 2 != Stage 3"
        );
        assert_eq!(
            fs::read(&emit_2_bc).expect("read emit_2"),
            fs::read(&emit_3_bc).expect("read emit_3"),
            "emit.flowc Stage 2 != Stage 3"
        );
        assert_eq!(
            fs::read(&flowc_2).expect("read flowc_2"),
            fs::read(&flowc_3).expect("read flowc_3"),
            "flowc_native Stage 2 != Stage 3"
        );
        assert_eq!(
            fs::read(&emit_2).expect("read emit_2"),
            fs::read(&emit_3).expect("read emit_3"),
            "flow_emit_x64 Stage 2 != Stage 3"
        );
        println!(
            "FASE 7C FIXED-POINT VERIFIED (ZERO RUST): flowc_native_2 == flowc_native_3 ({} bytes), flow_emit_x64_2 == flow_emit_x64_3 ({} bytes)",
            fs::metadata(&flowc_2).expect("meta").len(),
            fs::metadata(&emit_2).expect("meta").len()
        );
        let _ = fs::remove_dir_all(&work_dir);
    }

    #[test]
    fn native_x64_fase7b_enums_match_zero_rust() {
        let work_dir = unique_bin_path("fase7b_enums_work");
        fs::create_dir_all(&work_dir).expect("mkdir fase7b_enums_work");

        // Build pure-FlowCode compiler (flowc_native) and native emitter (flow_emit_x64)
        let fc_src =
            fs::read_to_string("compiler_fc/main.flow").expect("read compiler_fc/main.flow");
        let fc_mod = parser::parse(&fc_src).expect("parse compiler_fc/main.flow");
        let fc_chk =
            compiler::check_module(fc_mod, Vec::new()).expect("check compiler_fc/main.flow");
        let mut fc_ir = ir::lower_project(&fc_chk).expect("lower compiler_fc/main.flow");
        ir::verify(&fc_ir).expect("verify compiler_fc/main.flow");
        ir::optimize(&mut fc_ir).expect("optimize compiler_fc/main.flow");
        let fc_elf = native_x64::compile_elf64(&fc_ir).expect("compile flowc_native");
        let flowc_bin = work_dir.join("flowc_native");
        fs::write(&flowc_bin, &fc_elf).expect("write flowc_native");
        fs::set_permissions(&flowc_bin, fs::Permissions::from_mode(0o755))
            .expect("chmod flowc_native");

        let em_src = fs::read_to_string("compiler_fc/native_x64.flow")
            .expect("read compiler_fc/native_x64.flow");
        let em_mod = parser::parse(&em_src).expect("parse compiler_fc/native_x64.flow");
        let em_chk =
            compiler::check_module(em_mod, Vec::new()).expect("check compiler_fc/native_x64.flow");
        let mut em_ir = ir::lower_project(&em_chk).expect("lower compiler_fc/native_x64.flow");
        ir::verify(&em_ir).expect("verify compiler_fc/native_x64.flow");
        ir::optimize(&mut em_ir).expect("optimize compiler_fc/native_x64.flow");
        let em_elf = native_x64::compile_elf64(&em_ir).expect("compile flow_emit_x64");
        let emit_bin = work_dir.join("flow_emit_x64");
        fs::write(&emit_bin, &em_elf).expect("write flow_emit_x64");
        fs::set_permissions(&emit_bin, fs::Permissions::from_mode(0o755))
            .expect("chmod flow_emit_x64");

        let run_v2_zero_rust = |name: &str, src: &str| {
            let (exp_out, exp_err) = run_interp_and_vm_both(src);
            let src_path = work_dir.join(format!("{name}.flow"));
            let bc_path = work_dir.join(format!("{name}.flowc"));
            let elf_path = work_dir.join(name);
            fs::write(&src_path, src).expect("write .flow source");

            let c_out = Command::new(&flowc_bin)
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .args([&src_path, &bc_path])
                .output()
                .expect("run flowc_native");
            assert_eq!(
                c_out.status.code(),
                Some(0),
                "{name} flowc_native failed: stdout={} stderr={}",
                String::from_utf8_lossy(&c_out.stdout),
                String::from_utf8_lossy(&c_out.stderr)
            );
            let bc_bytes = fs::read(&bc_path).expect("read .flowc v2 from flowc_native");
            assert_eq!(bc_bytes[4], 2, "expected .flowc v2 header for enum program");

            // Cross-verify the self-hosted .flowc v2 artifact decodes & runs on Rust's VM
            let decoded = artifact::decode(&bc_bytes).expect("decode flowc_native .flowc v2");
            let mut vm_out = Vec::new();
            let mut vm_err = Vec::new();
            vm::run(
                &decoded,
                Cursor::new(Vec::<u8>::new()),
                &mut vm_out,
                &mut vm_err,
                ".",
                false,
                Vec::new(),
                Vec::new(),
            )
            .expect("run flowc_native .flowc v2 on VM");
            assert_eq!(String::from_utf8_lossy(&vm_out), exp_out);
            assert_eq!(String::from_utf8_lossy(&vm_err), exp_err);

            let e_out = Command::new(&emit_bin)
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .args([&bc_path, &elf_path])
                .output()
                .expect("run flow_emit_x64");
            assert_eq!(
                e_out.status.code(),
                Some(0),
                "{name} flow_emit_x64 failed: stderr={}",
                String::from_utf8_lossy(&e_out.stderr)
            );
            let elf = fs::read(&elf_path).expect("read emitted elf");
            assert_eq!(&elf[..4], b"\x7fELF");
            let seg1_flags = u32::from_le_bytes(elf[68..72].try_into().expect("seg1 flags"));
            let seg2_flags = u32::from_le_bytes(elf[124..128].try_into().expect("seg2 flags"));
            assert_eq!(seg1_flags, 5, "code/rodata must be PF_R|PF_X");
            assert_eq!(seg2_flags, 6, ".bss must be PF_R|PF_W");
            fs::set_permissions(&elf_path, fs::Permissions::from_mode(0o755)).expect("chmod elf");

            let r_out = Command::new(&elf_path)
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .output()
                .expect("run emitted enum elf");
            assert_eq!(
                r_out.status.code(),
                Some(0),
                "{name} runtime failed: stderr={}",
                String::from_utf8_lossy(&r_out.stderr)
            );
            assert_eq!(String::from_utf8_lossy(&r_out.stdout), exp_out);
            assert_eq!(String::from_utf8_lossy(&r_out.stderr), exp_err);
            println!(
                "fase7b FULL ZERO-RUST enum/match {name}: flowc={} B -> ELF64={} B (VM + native exact parity!)",
                bc_bytes.len(),
                elf.len()
            );
        };

        // 1. Recursive AST enum from examples/phase3/01-enum-match.flow
        let p3_src = fs::read_to_string("examples/phase3/01-enum-match.flow")
            .expect("read examples/phase3/01-enum-match.flow");
        run_v2_zero_rust("phase3_01_enum_match", &p3_src);

        // 2. Unit variants + multi-field variants + wildcard match
        let multi_src = r#"
use io

#Token
    Num value:int
    Pair left:int right:int
    Eof

@score tok:#Token
    tok -> match
        Num v ->
            v -> back
        Pair a b ->
            a * 10 + b -> back
        _ ->
            0 -> back

@main
    Token.Num 7 -> t1
    Token.Pair 3 4 -> t2
    Token.Eof -> t3
    t1 -> score -> io.show
    t2 -> score -> io.show
    t3 -> score -> io.show
"#;
        run_v2_zero_rust("enum_unit_pair_wildcard", multi_src);

        let _ = fs::remove_dir_all(&work_dir);
    }

    #[test]
    fn native_x64_hardening_and_phase2_stdlib_zero_rust() {
        let work_dir = unique_bin_path("hardening_p2_work");
        fs::create_dir_all(&work_dir).expect("mkdir hardening_p2_work");

        let fc_src =
            fs::read_to_string("compiler_fc/main.flow").expect("read compiler_fc/main.flow");
        let fc_mod = parser::parse(&fc_src).expect("parse compiler_fc/main.flow");
        let fc_chk =
            compiler::check_module(fc_mod, Vec::new()).expect("check compiler_fc/main.flow");
        let mut fc_ir = ir::lower_project(&fc_chk).expect("lower compiler_fc/main.flow");
        ir::verify(&fc_ir).expect("verify compiler_fc/main.flow");
        ir::optimize(&mut fc_ir).expect("optimize compiler_fc/main.flow");
        let fc_elf = native_x64::compile_elf64(&fc_ir).expect("compile flowc_native");
        let flowc_bin = work_dir.join("flowc_native");
        fs::write(&flowc_bin, &fc_elf).expect("write flowc_native");
        fs::set_permissions(&flowc_bin, fs::Permissions::from_mode(0o755))
            .expect("chmod flowc_native");

        let em_src = fs::read_to_string("compiler_fc/native_x64.flow")
            .expect("read compiler_fc/native_x64.flow");
        let em_mod = parser::parse(&em_src).expect("parse compiler_fc/native_x64.flow");
        let em_chk =
            compiler::check_module(em_mod, Vec::new()).expect("check compiler_fc/native_x64.flow");
        let mut em_ir = ir::lower_project(&em_chk).expect("lower compiler_fc/native_x64.flow");
        ir::verify(&em_ir).expect("verify compiler_fc/native_x64.flow");
        ir::optimize(&mut em_ir).expect("optimize compiler_fc/native_x64.flow");
        let em_elf = native_x64::compile_elf64(&em_ir).expect("compile flow_emit_x64");
        let emit_bin = work_dir.join("flow_emit_x64");
        fs::write(&emit_bin, &em_elf).expect("write flow_emit_x64");
        fs::set_permissions(&emit_bin, fs::Permissions::from_mode(0o755))
            .expect("chmod flow_emit_x64");

        // 1. Non-exhaustive match must be rejected.
        let non_exh_path = work_dir.join("non_exh.flow");
        let non_exh_bc = work_dir.join("non_exh.flowc");
        fs::write(
            &non_exh_path,
            "use io\n#Color\n    Red\n    Green\n    Blue\n@main\n    Color.Red -> c\n    c -> match\n        Red ->\n            \"r\" -> io.show\n        Green ->\n            \"g\" -> io.show\n",
        )
        .expect("write non_exh");
        let ne_out = Command::new(&flowc_bin)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .args([&non_exh_path, &non_exh_bc])
            .output()
            .expect("run flowc_native on non_exh");
        assert_ne!(ne_out.status.code(), Some(0));
        assert!(
            String::from_utf8_lossy(&ne_out.stderr).contains("non-exhaustive match"),
            "unexpected non_exh stderr: {}",
            String::from_utf8_lossy(&ne_out.stderr)
        );

        // 2. Duplicate match arm must be rejected.
        let dup_path = work_dir.join("dup_arm.flow");
        let dup_bc = work_dir.join("dup_arm.flowc");
        fs::write(
            &dup_path,
            "use io\n#Color\n    Red\n    Green\n@main\n    Color.Red -> c\n    c -> match\n        Red ->\n            \"r1\" -> io.show\n        Red ->\n            \"r2\" -> io.show\n        Green ->\n            \"g\" -> io.show\n",
        )
        .expect("write dup_arm");
        let da_out = Command::new(&flowc_bin)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .args([&dup_path, &dup_bc])
            .output()
            .expect("run flowc_native on dup_arm");
        assert_ne!(da_out.status.code(), Some(0));
        assert!(
            String::from_utf8_lossy(&da_out.stderr).contains("duplicate match arm"),
            "unexpected dup_arm stderr: {}",
            String::from_utf8_lossy(&da_out.stderr)
        );

        let run_path_zero_rust = |name: &str, path: &std::path::Path, exp_stdout: &str| {
            let bc = work_dir.join(format!("{name}.flowc"));
            let elf = work_dir.join(name);
            let c_out = Command::new(&flowc_bin)
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .args([path, &bc])
                .output()
                .expect("run flowc_native");
            assert_eq!(
                c_out.status.code(),
                Some(0),
                "{name} compile failed: stderr={}",
                String::from_utf8_lossy(&c_out.stderr)
            );
            let e_out = Command::new(&emit_bin)
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .args([&bc, &elf])
                .output()
                .expect("run flow_emit_x64");
            assert_eq!(
                e_out.status.code(),
                Some(0),
                "{name} emit failed: stderr={}",
                String::from_utf8_lossy(&e_out.stderr)
            );
            fs::set_permissions(&elf, fs::Permissions::from_mode(0o755)).expect("chmod elf");
            let r_out = Command::new(&elf)
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .output()
                .expect("run elf");
            assert_eq!(
                r_out.status.code(),
                Some(0),
                "{name} runtime failed: stderr={}",
                String::from_utf8_lossy(&r_out.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&r_out.stdout),
                exp_stdout,
                "{name} stdout mismatch"
            );
        };

        // 3. String / bool / int enum payloads formatted via en_field_tys
        let payload_src = "use io\n#Msg\n    Text s:string\n    Flag b:bool\n    Num n:int\n    Empty\n@main\n    Msg.Text \"halo\" -> m1\n    Msg.Flag true -> m2\n    Msg.Num 42 -> m3\n    Msg.Empty -> m4\n    m1 -> match\n        Text s ->\n            s -> io.show\n        Flag b ->\n            b -> io.show\n        Num n ->\n            n -> io.show\n        Empty ->\n            \"empty\" -> io.show\n    m2 -> match\n        Text s ->\n            s -> io.show\n        Flag b ->\n            b -> io.show\n        Num n ->\n            n -> io.show\n        Empty ->\n            \"empty\" -> io.show\n    m3 -> match\n        Text s ->\n            s -> io.show\n        Flag b ->\n            b -> io.show\n        Num n ->\n            n -> io.show\n        Empty ->\n            \"empty\" -> io.show\n    m4 -> match\n        Text s ->\n            s -> io.show\n        Flag b ->\n            b -> io.show\n        Num n ->\n            n -> io.show\n        Empty ->\n            \"empty\" -> io.show\n";
        let (p_exp_out, _) = run_interp_and_vm_both(payload_src);
        let p_path = work_dir.join("enum_payloads.flow");
        fs::write(&p_path, payload_src).expect("write enum_payloads");
        run_path_zero_rust("enum_payloads", &p_path, &p_exp_out);

        // 4. Multi-module alias loading (examples/phase2/50-module-import-alias/main.flow)
        run_path_zero_rust(
            "p2_50_mod_alias",
            std::path::Path::new("examples/phase2/50-module-import-alias/main.flow"),
            "1764\n",
        );

        // 5. Phase 2 stdlib examples verified exact vs interpreter
        for (name, rel_path) in [
            ("p2_03", "examples/phase2/03-integer-overflow.flow"),
            ("p2_05", "examples/phase2/05-collections.flow"),
            ("p2_06", "examples/phase2/06-maps.flow"),
            ("p2_07", "examples/phase2/07-sets.flow"),
            ("p2_08", "examples/phase2/08-queues.flow"),
            ("p2_09", "examples/phase2/09-priority-queue.flow"),
            ("p2_10", "examples/phase2/10-take-skip.flow"),
            ("p2_11", "examples/phase2/11-reductions.flow"),
            ("p2_12", "examples/phase2/12-min-max.flow"),
            ("p2_13", "examples/phase2/13-search.flow"),
            ("p2_14", "examples/phase2/14-any-all.flow"),
            ("p2_15", "examples/phase2/15-reverse-iteration.flow"),
            (
                "p2_17",
                "examples/phase2/17-option-result-custom-errors.flow",
            ),
            (
                "p2_19",
                "examples/phase2/19-option-result-fallback-functions.flow",
            ),
            ("p2_33", "examples/phase2/33-list-filter.flow"),
            ("p2_34", "examples/phase2/34-list-map.flow"),
            ("p2_35", "examples/phase2/35-list-flatten.flow"),
            ("p2_36", "examples/phase2/36-list-filter-map.flow"),
            ("p2_37", "examples/phase2/37-list-concatenate.flow"),
            ("p2_40", "examples/phase2/40-debug-assert.flow"),
            ("p2_45", "examples/phase2/45-sys-target-os.flow"),
            ("p2_46", "examples/phase2/46-list-for-each.flow"),
            ("p2_47", "examples/phase2/47-list-fold.flow"),
        ] {
            let src = fs::read_to_string(rel_path).expect("read phase2 example");
            let (exp_out, _) = run_interp_and_vm_both(&src);
            run_path_zero_rust(name, std::path::Path::new(rel_path), &exp_out);
        }

        // 6. Helper-before-constructor enum match with standalone `io.show <arg>` inside arms
        let fwd_src = "use io\n#Msg\n    Text s:string\n    Flag b:bool\n    Num n:int\n    Empty\n@show_msg m:#Msg\n    m -> match\n        Text s ->\n            io.show s\n        Flag b ->\n            io.show b\n        Num n ->\n            io.show n\n        Empty ->\n            io.show \"empty\"\n@main\n    Msg.Text \"halo\" -> show_msg\n    Msg.Flag true -> show_msg\n    Msg.Num 42 -> show_msg\n    Msg.Empty -> show_msg\n";
        let (fwd_exp_out, _) = run_interp_and_vm_both(fwd_src);
        let fwd_path = work_dir.join("enum_fwd_standalone.flow");
        fs::write(&fwd_path, fwd_src).expect("write enum_fwd_standalone");
        run_path_zero_rust("enum_fwd_standalone", &fwd_path, &fwd_exp_out);

        // 7. Path utilities & real sys_stat check (runs with cwd = crate root FLOW-CODE/)
        run_path_zero_rust(
            "p2_24",
            std::path::Path::new("examples/phase2/24-path-utilities.flow"),
            "examples/phase2\n24-path-utilities.flow\nflow\ntrue\n",
        );

        // 8. debug.print writes formatted value to stderr and keeps stdout empty
        {
            let bc48 = work_dir.join("p2_48.flowc");
            let elf48 = work_dir.join("p2_48");
            let c48 = Command::new(&flowc_bin)
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .args([
                    "examples/phase2/48-debug-print.flow",
                    &bc48.to_string_lossy(),
                ])
                .output()
                .expect("compile p2_48");
            assert_eq!(c48.status.code(), Some(0));
            let e48 = Command::new(&emit_bin)
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .args([&bc48, &elf48])
                .output()
                .expect("emit p2_48");
            assert_eq!(e48.status.code(), Some(0));
            fs::set_permissions(&elf48, fs::Permissions::from_mode(0o755)).expect("chmod p2_48");
            let r48 = Command::new(&elf48)
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .output()
                .expect("run p2_48");
            assert_eq!(r48.status.code(), Some(0));
            assert_eq!(String::from_utf8_lossy(&r48.stdout), "");
            assert_eq!(
                String::from_utf8_lossy(&r48.stderr),
                "<source:0>:5:5: [1, 2, 3]\n"
            );
        }

        // 9. option.expect(None), result.expect(Err), and list bounds/capacity errors
        let bnd_src = "use collections\nuse result\nuse io\n@main\n    [1, 2] -> collections.insert 5 9 -> result.is_err -> io.show\n    [1, 2] -> collections.swap_remove 5 -> result.is_err -> io.show\n    0 - 1 -> collections.list_with_capacity -> result.is_err -> io.show\n";
        let bnd_path = work_dir.join("bounds_cap.flow");
        fs::write(&bnd_path, bnd_src).expect("write bounds_cap");
        run_path_zero_rust("bounds_cap", &bnd_path, "true\ntrue\ntrue\n");

        for (ename, esrc, expected_err) in [
            (
                "expect_none",
                "use option\nuse collections\nuse io\n@main\n    [1, 2] -> collections.find 9 -> option.expect \"missing key\" -> io.show\n",
                "option.expect failed: missing key",
            ),
            (
                "expect_err",
                "use result\nuse math\nuse io\n@main\n    5 -> math.clamp 10 0 -> result.expect \"bad range\" -> io.show\n",
                "result.expect failed: bad range",
            ),
        ] {
            let ep = work_dir.join(format!("{ename}.flow"));
            let eb = work_dir.join(format!("{ename}.flowc"));
            let ee = work_dir.join(ename);
            fs::write(&ep, esrc).expect("write expect edge");
            assert_eq!(
                Command::new(&flowc_bin)
                    .env_clear()
                    .env("PATH", "/usr/bin:/bin")
                    .args([&ep, &eb])
                    .output()
                    .expect("compile expect edge")
                    .status
                    .code(),
                Some(0)
            );
            assert_eq!(
                Command::new(&emit_bin)
                    .env_clear()
                    .env("PATH", "/usr/bin:/bin")
                    .args([&eb, &ee])
                    .output()
                    .expect("emit expect edge")
                    .status
                    .code(),
                Some(0)
            );
            fs::set_permissions(&ee, fs::Permissions::from_mode(0o755)).expect("chmod expect edge");
            let ro = Command::new(&ee)
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .output()
                .expect("run expect edge");
            assert_eq!(ro.status.code(), Some(1));
            assert!(
                String::from_utf8_lossy(&ro.stderr).contains(expected_err),
                "{ename} unexpected stderr: {}",
                String::from_utf8_lossy(&ro.stderr)
            );
        }

        let _ = fs::remove_dir_all(&work_dir);
    }

    #[test]
    fn native_x64_phase2_complete_zero_rust() {
        let work_dir = unique_bin_path("p2_complete_work");
        fs::create_dir_all(&work_dir).expect("mkdir p2_complete_work");

        let fc_src =
            fs::read_to_string("compiler_fc/main.flow").expect("read compiler_fc/main.flow");
        let fc_mod = parser::parse(&fc_src).expect("parse compiler_fc/main.flow");
        let fc_chk =
            compiler::check_module(fc_mod, Vec::new()).expect("check compiler_fc/main.flow");
        let mut fc_ir = ir::lower_project(&fc_chk).expect("lower compiler_fc/main.flow");
        ir::verify(&fc_ir).expect("verify compiler_fc/main.flow");
        ir::optimize(&mut fc_ir).expect("optimize compiler_fc/main.flow");
        let fc_elf = native_x64::compile_elf64(&fc_ir).expect("compile flowc_native");
        let flowc_bin = work_dir.join("flowc_native");
        fs::write(&flowc_bin, &fc_elf).expect("write flowc_native");
        fs::set_permissions(&flowc_bin, fs::Permissions::from_mode(0o755))
            .expect("chmod flowc_native");

        let em_src = fs::read_to_string("compiler_fc/native_x64.flow")
            .expect("read compiler_fc/native_x64.flow");
        let em_mod = parser::parse(&em_src).expect("parse compiler_fc/native_x64.flow");
        let em_chk =
            compiler::check_module(em_mod, Vec::new()).expect("check compiler_fc/native_x64.flow");
        let mut em_ir = ir::lower_project(&em_chk).expect("lower compiler_fc/native_x64.flow");
        ir::verify(&em_ir).expect("verify compiler_fc/native_x64.flow");
        ir::optimize(&mut em_ir).expect("optimize compiler_fc/native_x64.flow");
        let em_elf = native_x64::compile_elf64(&em_ir).expect("compile flow_emit_x64");
        let emit_bin = work_dir.join("flow_emit_x64");
        fs::write(&emit_bin, &em_elf).expect("write flow_emit_x64");
        fs::set_permissions(&emit_bin, fs::Permissions::from_mode(0o755))
            .expect("chmod flow_emit_x64");

        let run_zero_rust_in = |name: &str, rel_path: &str, run_cwd: &str, exp_stdout: &str| {
            let bc = work_dir.join(format!("{name}.flowc"));
            let elf = work_dir.join(name);
            let c_out = Command::new(&flowc_bin)
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .args([rel_path, &bc.to_string_lossy()])
                .output()
                .expect("run flowc_native");
            assert_eq!(
                c_out.status.code(),
                Some(0),
                "{name} compile failed: stderr={}",
                String::from_utf8_lossy(&c_out.stderr)
            );
            let e_out = Command::new(&emit_bin)
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .args([&bc, &elf])
                .output()
                .expect("run flow_emit_x64");
            assert_eq!(
                e_out.status.code(),
                Some(0),
                "{name} emit failed: stderr={}",
                String::from_utf8_lossy(&e_out.stderr)
            );
            fs::set_permissions(&elf, fs::Permissions::from_mode(0o755)).expect("chmod elf");
            let r_out = Command::new(&elf)
                .current_dir(run_cwd)
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .output()
                .expect("run elf");
            assert_eq!(
                r_out.status.code(),
                Some(0),
                "{name} runtime failed: stderr={}",
                String::from_utf8_lossy(&r_out.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&r_out.stdout),
                exp_stdout,
                "{name} stdout mismatch"
            );
        };

        for (name, rel_path) in [
            ("p2_01", "examples/phase2/01-math.flow"),
            ("p2_02", "examples/phase2/02-character.flow"),
            ("p2_04", "examples/phase2/04-text.flow"),
            ("p2_21", "examples/phase2/21-option-result-combinators.flow"),
            ("p2_26", "examples/phase2/26-debug-format.flow"),
            ("p2_27", "examples/phase2/27-list-algorithms.flow"),
            ("p2_28", "examples/phase2/28-value-copy.flow"),
            ("p2_29", "examples/phase2/29-human-display.flow"),
            ("p2_31", "examples/phase2/31-struct-ordering.flow"),
            ("p2_32", "examples/phase2/32-struct-sets.flow"),
            ("p2_49", "examples/phase2/49-numeric-conversions.flow"),
        ] {
            let src = fs::read_to_string(rel_path).expect("read phase2 example");
            let (exp_out, _) = run_interp_and_vm_both(&src);
            run_zero_rust_in(name, rel_path, ".", &exp_out);
        }

        // 23-file-metadata reads "23-file-metadata.flow" relative to cwd.
        {
            let rel_path = "examples/phase2/23-file-metadata.flow";
            let src = fs::read_to_string(rel_path).expect("read 23-file-metadata.flow");
            let module = parser::parse(&src).expect("parse 23-file-metadata.flow");
            let mut interp_out = Vec::new();
            let mut interp_err = Vec::new();
            runtime::run_in_with_process_and_args_and_stderr(
                &module,
                Cursor::new(Vec::<u8>::new()),
                &mut interp_out,
                &mut interp_err,
                "examples/phase2",
                false,
                Vec::new(),
            )
            .expect("interp 23-file-metadata.flow");
            let exp_out = String::from_utf8(interp_out).expect("utf8");
            run_zero_rust_in("p2_23", rel_path, "examples/phase2", &exp_out);
        }

        let _ = fs::remove_dir_all(&work_dir);
    }

    #[test]
    fn native_x64_fase7a_fs_syscalls_zero_rust() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::symlink;

        let work_dir = unique_bin_path("fase7a_fs_work");
        fs::create_dir_all(&work_dir).expect("mkdir fase7a_fs_work");

        let fc_src =
            fs::read_to_string("compiler_fc/main.flow").expect("read compiler_fc/main.flow");
        let fc_mod = parser::parse(&fc_src).expect("parse compiler_fc/main.flow");
        let fc_chk =
            compiler::check_module(fc_mod, Vec::new()).expect("check compiler_fc/main.flow");
        let mut fc_ir = ir::lower_project(&fc_chk).expect("lower compiler_fc/main.flow");
        ir::verify(&fc_ir).expect("verify compiler_fc/main.flow");
        ir::optimize(&mut fc_ir).expect("optimize compiler_fc/main.flow");
        let fc_elf = native_x64::compile_elf64(&fc_ir).expect("compile flowc_native");
        let flowc_bin = work_dir.join("flowc_native");
        fs::write(&flowc_bin, &fc_elf).expect("write flowc_native");
        fs::set_permissions(&flowc_bin, fs::Permissions::from_mode(0o755))
            .expect("chmod flowc_native");

        let em_src = fs::read_to_string("compiler_fc/native_x64.flow")
            .expect("read compiler_fc/native_x64.flow");
        let em_mod = parser::parse(&em_src).expect("parse compiler_fc/native_x64.flow");
        let em_chk =
            compiler::check_module(em_mod, Vec::new()).expect("check compiler_fc/native_x64.flow");
        let mut em_ir = ir::lower_project(&em_chk).expect("lower compiler_fc/native_x64.flow");
        ir::verify(&em_ir).expect("verify compiler_fc/native_x64.flow");
        ir::optimize(&mut em_ir).expect("optimize compiler_fc/native_x64.flow");
        let em_elf = native_x64::compile_elf64(&em_ir).expect("compile flow_emit_x64");
        let emit_bin = work_dir.join("flow_emit_x64");
        fs::write(&emit_bin, &em_elf).expect("write flow_emit_x64");
        fs::set_permissions(&emit_bin, fs::Permissions::from_mode(0o755))
            .expect("chmod flow_emit_x64");

        // Prepare fixtures for non-UTF-8 rejection, >250 entry getdents64 loop, and symlink safety.
        let run_dir = work_dir.join("run");
        fs::create_dir_all(run_dir.join("bad")).expect("mkdir bad");
        fs::write(
            run_dir.join("bad").join(OsStr::from_bytes(&[0xff, 0xfe])),
            b"x",
        )
        .expect("write non-utf8 file");

        fs::create_dir_all(run_dir.join("big")).expect("mkdir big");
        for i in 0..250 {
            fs::write(run_dir.join("big").join(format!("f_{i:03}.txt")), b"").expect("write big");
        }

        let keep_dir = run_dir.join("keep");
        fs::create_dir_all(&keep_dir).expect("mkdir keep");
        let keep_file = keep_dir.join("secret.txt");
        fs::write(&keep_file, b"MUST SURVIVE").expect("write secret");

        let tree_deep = run_dir.join("tree/a/b");
        fs::create_dir_all(&tree_deep).expect("mkdir tree");
        for i in 0..250 {
            fs::write(run_dir.join("tree/a").join(format!("t_{i:03}.txt")), b"x")
                .expect("write tree file");
        }
        fs::write(tree_deep.join("deep.txt"), b"deep").expect("write deep");
        symlink(&keep_dir, run_dir.join("tree/link_keep")).expect("symlink inner");
        symlink(&keep_dir, run_dir.join("top_link")).expect("symlink top");
        fs::write(run_dir.join("reg.txt"), b"hi").expect("write reg");

        let prog = r#"use collections
use fs
use io
use result

@main
    "sub/nested" -> nested
    "" -> fs.create_dir_all -> result.is_err -> io.show
    nested -> fs.create_dir_all -> result.is_ok -> io.show
    nested -> fs.create_dir_all -> result.is_ok -> io.show
    nested -> fs.join "z.txt" -> fz
    nested -> fs.join "a.txt" -> fa
    nested -> fs.join "m.txt" -> fm
    nested -> fs.join "r.txt" -> fr
    "hello z" -> fs.write fz -> result.is_ok -> io.show
    "hello a" -> fs.write fa -> result.is_ok -> io.show
    fa -> fs.create_dir_all -> result.is_err -> io.show
    nested -> fs.read_dir -> result.unwrap -> rd1
    rd1 -> collections.count -> io.show
    rd1 -> collections.at 0 | "ERR" -> io.show
    rd1 -> collections.at 1 | "ERR" -> io.show
    "missing_dir" -> fs.read_dir -> result.is_err -> io.show
    fa -> fs.read_dir -> result.is_err -> io.show
    "bad" -> fs.read_dir -> result.is_err -> io.show
    "big" -> fs.read_dir -> result.unwrap -> big_l
    big_l -> collections.count -> io.show
    big_l -> collections.at 0 | "ERR" -> io.show
    big_l -> collections.at 249 | "ERR" -> io.show
    fa -> fs.copy fm -> result.is_ok -> io.show
    fm -> fs.read | "ERR" -> io.show
    "nope.txt" -> fs.copy "dst.txt" -> result.is_err -> io.show
    nested -> fs.join "b1.bin" -> b1
    nested -> fs.join "b2.bin" -> b2
    [0, 65, 255, 10] -> fs.write_bytes b1 -> result.is_ok -> io.show
    b1 -> fs.copy b2 -> result.is_ok -> io.show
    b2 -> fs.read_bytes -> result.unwrap -> collections.count -> io.show
    fm -> fs.rename fr -> result.is_ok -> io.show
    fm -> fs.exists -> result.unwrap -> io.show
    fr -> fs.exists -> result.unwrap -> io.show
    "nope.txt" -> fs.rename "dst2.txt" -> result.is_err -> io.show
    fr -> fs.remove -> result.is_ok -> io.show
    fr -> fs.remove -> result.is_err -> io.show
    nested -> fs.remove -> result.is_err -> io.show
    "" -> fs.remove_dir_all -> result.is_err -> io.show
    "missing" -> fs.remove_dir_all -> result.is_err -> io.show
    "reg.txt" -> fs.remove_dir_all -> result.is_err -> io.show
    "top_link" -> fs.remove_dir_all -> result.is_err -> io.show
    "tree" -> fs.remove_dir_all -> result.is_ok -> io.show
    "tree" -> fs.exists -> result.unwrap -> io.show
    "keep/secret.txt" -> fs.read | "GONE" -> io.show
"#;
        let prog_path = work_dir.join("fs7a.flow");
        let bc_path = work_dir.join("fs7a.flowc");
        let exe_path = work_dir.join("fs7a_bin");
        fs::write(&prog_path, prog).expect("write fs7a.flow");

        let c_out = Command::new(&flowc_bin)
            .args([prog_path.to_str().unwrap(), bc_path.to_str().unwrap()])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .output()
            .expect("run flowc_native");
        assert_eq!(
            c_out.status.code(),
            Some(0),
            "flowc_native failed: {}",
            String::from_utf8_lossy(&c_out.stderr)
        );
        let e_out = Command::new(&emit_bin)
            .args([bc_path.to_str().unwrap(), exe_path.to_str().unwrap()])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .output()
            .expect("run flow_emit_x64");
        assert_eq!(
            e_out.status.code(),
            Some(0),
            "flow_emit_x64 failed: {}",
            String::from_utf8_lossy(&e_out.stderr)
        );
        fs::set_permissions(&exe_path, fs::Permissions::from_mode(0o755)).expect("chmod fs7a_bin");

        let r_out = Command::new(&exe_path)
            .current_dir(&run_dir)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .output()
            .expect("run fs7a_bin");
        assert_eq!(
            r_out.status.code(),
            Some(0),
            "fs7a_bin failed: {}",
            String::from_utf8_lossy(&r_out.stderr)
        );
        let expected = [
            "true",
            "true",
            "true",
            "true",
            "true",
            "true",
            "2",
            "a.txt",
            "z.txt",
            "true",
            "true",
            "true",
            "250",
            "f_000.txt",
            "f_249.txt",
            "true",
            "hello a",
            "true",
            "true",
            "true",
            "4",
            "true",
            "false",
            "true",
            "true",
            "true",
            "true",
            "true",
            "true",
            "true",
            "true",
            "true",
            "true",
            "false",
            "MUST SURVIVE",
        ]
        .join("\n")
            + "\n";
        assert_eq!(String::from_utf8_lossy(&r_out.stdout), expected);
        assert!(!run_dir.join("tree").exists());
        assert!(keep_file.exists());
        assert!(
            run_dir
                .join("top_link")
                .symlink_metadata()
                .unwrap()
                .file_type()
                .is_symlink()
        );

        let _ = fs::remove_dir_all(&work_dir);
    }
}
