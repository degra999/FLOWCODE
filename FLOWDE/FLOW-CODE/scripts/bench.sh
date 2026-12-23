#!/bin/sh
set -eu

ROOT_DIR=$(pwd)
FLOWC="$ROOT_DIR/FLOW-CODE/bin/flowc"
TMP_DIR=$(mktemp -d /tmp/fc_bench.XXXXXX)
trap 'rm -rf "$TMP_DIR"' EXIT

cat > "$TMP_DIR/int_sum.flow" << 'EOF'
use io
use convert
@main
    0 -> set acc
    1 -> set i
    loop 5000000
        acc + i -> acc
        i + 1 -> i
    acc -> convert.to_str -> io.show
EOF

cat > "$TMP_DIR/mix_loop.flow" << 'EOF'
use io
use math
use convert
@main
    1 -> set h
    0 -> set i
    loop 2000000
        h -> math.bit_xor i -> t
        t -> math.wrapping_mul 2654435761 -> h
        i + 1 -> i
    h -> convert.to_str -> io.show
EOF

cat > "$TMP_DIR/str_churn.flow" << 'EOF'
use io
use text
use convert
@main
    "" -> set acc
    0 -> set i
    loop 200000
        i -> convert.to_str -> s
        "item_" -> text.append s -> tmp
        tmp -> acc
        i + 1 -> i
    acc -> io.show
EOF

cat > "$TMP_DIR/struct_scan.flow" << 'EOF'
use io
use convert
#Point
    x:int
    y:int
@main
    0 -> set total
    0 -> set i
    loop 500000
        Point i i -> p
        p.x -> px
        p.y -> py
        total + px -> t1
        t1 + py -> total
        i + 1 -> i
    total -> convert.to_str -> io.show
EOF

cat > "$TMP_DIR/list_build.flow" << 'EOF'
use io
use collections
use convert
@main
    collections.list_new -> set xs
    0 -> set i
    loop 100000
        xs -> collections.add i -> xs
        i + 1 -> i
    xs -> collections.sum -> s
    xs -> collections.count -> convert.to_str -> io.show
EOF

python3 - "$FLOWC" "$TMP_DIR" << 'PY'
import os, statistics, subprocess, sys, time

flowc = sys.argv[1]
td = sys.argv[2]
env = {"PATH": "/usr/bin:/bin"}
workloads = ["int_sum", "mix_loop", "str_churn", "struct_scan", "list_build"]
runs = 5

print("FLOWCODE_BENCH_BASELINE (Phase 8.1)")
print(f"{'workload':<14} {'compile_ms':>10} {'size_b':>9} {'med_ms':>9} {'mean_ms':>9} {'rss_kb':>8} stdout")
for name in workloads:
    src = os.path.join(td, f"{name}.flow")
    out_bin = os.path.join(td, name)
    t0 = time.perf_counter()
    c = subprocess.run([flowc, "build", src, "-o", out_bin, "--native"], env=env, capture_output=True, text=True)
    compile_ms = (time.perf_counter() - t0) * 1000.0
    if c.returncode != 0:
        print(f"{name:<14} COMPILE_FAIL: {c.stderr.strip()}")
        sys.exit(1)
    size_b = os.path.getsize(out_bin)
    times = []
    max_rss = 0
    stdout_val = ""
    for _ in range(runs):
        r_fd, w_fd = os.pipe()
        s0 = time.perf_counter()
        pid = os.fork()
        if pid == 0:
            os.close(r_fd)
            os.dup2(w_fd, 1)
            os.close(w_fd)
            os.execve(out_bin, [out_bin], env)
        os.close(w_fd)
        chunks = []
        while True:
            buf = os.read(r_fd, 4096)
            if not buf:
                break
            chunks.append(buf)
        os.close(r_fd)
        _, status, rusage = os.wait4(pid, 0)
        elapsed_ms = (time.perf_counter() - s0) * 1000.0
        rc = os.waitstatus_to_exitcode(status)
        if rc != 0:
            print(f"{name:<14} RUN_FAIL rc={rc}")
            sys.exit(1)
        out = b"".join(chunks).decode().strip()
        if not stdout_val:
            stdout_val = out
        elif out != stdout_val:
            print(f"{name:<14} OUTPUT_MISMATCH {out!r} != {stdout_val!r}")
            sys.exit(1)
        times.append(elapsed_ms)
        if rusage.ru_maxrss > max_rss:
            max_rss = rusage.ru_maxrss
    med = statistics.median(times)
    mean = statistics.mean(times)
    print(f"{name:<14} {compile_ms:10.2f} {size_b:9d} {med:9.2f} {mean:9.2f} {max_rss:8d} {stdout_val}")
PY
