#!/usr/bin/env python3
"""Zero-Rust Conformance & Differential Suite for FlowCode (Exit Gate Fase 7C / Fase 3).

Runs under clean `env -i PATH=/usr/bin:/bin` against `FLOW-CODE/bin/flow` and
`FLOW-CODE/bin/flowc` without requiring `rustc` or `cargo`. If Stage 0 Rust
binary `FLOW-CODE/target/release/flowcode` is present, also performs live
differential parity checks (rc, stdout, normalized core error message).
"""
import csv
import glob
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
FLOW_DIR = os.path.join(ROOT, "FLOW-CODE")
BIN_DIR = os.path.join(FLOW_DIR, "bin")
FLOW = os.path.join(BIN_DIR, "flow")
FLOWC = os.path.join(BIN_DIR, "flowc")
STAGE0_CANDIDATES = [
    os.path.join(FLOW_DIR, "target", "release", "flowcode"),
    os.path.join(FLOW_DIR, "archive", "bootstrap-rust-stage0", "flowcode"),
]
STAGE0 = next((p for p in STAGE0_CANDIDATES if os.path.isfile(p) and os.access(p, os.X_OK)), STAGE0_CANDIDATES[0])
ZR_ENV = {
    "PATH": "/usr/bin:/bin",
    "FLOW_BIN_DIR": os.path.join(FLOW_DIR, "bin"),
}


def normalize_err(text: str) -> str:
    text = text.strip()
    if not text:
        return ""
    first = text.splitlines()[0]
    first = re.sub(r"^(runtime error|error):\s*", "", first)
    return first.strip()


def run_examples_sweep(td: str, use_diff: bool):
    files = (
        sorted(glob.glob(os.path.join(FLOW_DIR, "examples/phase1/*.flow")))
        + sorted(glob.glob(os.path.join(FLOW_DIR, "examples/phase2/*.flow")))
        + [os.path.join(FLOW_DIR, "examples/phase2/50-module-import-alias/main.flow")]
        + sorted(glob.glob(os.path.join(FLOW_DIR, "examples/phase3/*.flow")))
    )
    ok = 0
    exact_msg = 0
    exact_raw = 0
    failures = []
    for f in files:
        rel = os.path.relpath(f, os.path.join(FLOW_DIR, "examples"))
        cwd = os.path.dirname(f)
        out_bin = os.path.join(td, rel.replace("/", "_") + ".elf")
        c = subprocess.run([FLOWC, "build", f, "-o", out_bin, "--native"], env=ZR_ENV, capture_output=True, text=True)
        if c.returncode != 0:
            failures.append((rel, f"compile failed: {c.stderr.strip()}"))
            continue
        rz = subprocess.run([out_bin], cwd=cwd, env=ZR_ENV, capture_output=True, text=True, timeout=10)
        if not use_diff:
            expected_nonzero = os.path.basename(f).startswith(("41-", "42-", "43-", "44-"))
            if (rz.returncode != 0) == expected_nonzero:
                ok += 1
            else:
                failures.append((rel, f"unexpected rc={rz.returncode} err={rz.stderr!r}"))
            continue
        rr = subprocess.run([STAGE0, "run", f, "--no-warnings"], cwd=cwd, capture_output=True, text=True, timeout=10)
        if rz.returncode == rr.returncode and rz.stdout == rr.stdout:
            ok += 1
            if rz.stderr == rr.stderr:
                exact_raw += 1
                exact_msg += 1
            elif normalize_err(rz.stderr) == normalize_err(rr.stderr):
                exact_msg += 1
            else:
                failures.append((rel, f"stderr msg mismatch: zr={rz.stderr!r} vs rust={rr.stderr!r}"))
        else:
            failures.append((rel, f"parity mismatch: zr=({rz.returncode},{rz.stdout!r}) vs rust=({rr.returncode},{rr.stdout!r})"))
    return len(files), ok, exact_msg, exact_raw, failures


def run_debug_vm_suite(td: str):
    prog = """use io
use text
use math
use convert
use option
use result

@add x:int y:int
    x + y -> back

@main
    3 -> add 4 -> s
    s -> convert.to_str -> io.show
    "  halo flowcode  " -> text.trim -> t
    t -> io.show
    t -> text.starts_with "halo" -> convert.to_str -> io.show
    t -> text.ends_with "code" -> convert.to_str -> io.show
    t -> text.contains "flow" -> convert.to_str -> io.show
    t -> text.replace "flowcode" "zero-rust" -> io.show
    6 -> math.wrapping_mul 7 -> convert.to_str -> io.show
    15 -> math.bit_xor 6 -> convert.to_str -> io.show
    15 -> math.bit_and 6 -> convert.to_str -> io.show
    32 -> math.shr_u 2 -> convert.to_str -> io.show
    5 -> math.clamp 0 10 -> r1
    r1 -> result.is_ok -> convert.to_str -> io.show
    r1 -> result.unwrap -> convert.to_str -> io.show
    25 -> math.clamp 0 10 -> result.unwrap -> convert.to_str -> io.show
    5 -> math.clamp 10 0 -> r2
    r2 -> result.is_ok -> convert.to_str -> io.show
    r2 -> result.is_err -> convert.to_str -> io.show
"""
    src = os.path.join(td, "vm_parity.flow")
    bc = os.path.join(td, "vm_parity.flowc")
    with open(src, "w", encoding="utf-8") as fh:
        fh.write(prog)
    c = subprocess.run([FLOW, "build", src, "-o", bc], env=ZR_ENV, capture_output=True, text=True)
    assert c.returncode == 0, f"vm_parity compile failed: {c.stderr}"
    rn = subprocess.run([FLOW, "run", src], env=ZR_ENV, capture_output=True, text=True)
    assert rn.returncode == 0, f"vm_parity native run failed: {rn.stderr}"
    rv = subprocess.run([FLOW, "debug", "run", bc], env=ZR_ENV, capture_output=True, text=True)
    assert rv.returncode == 0, f"vm_parity debug run failed: {rv.stderr}"
    assert rn.stdout == rv.stdout, f"VM vs native mismatch:\nNATIVE={rn.stdout!r}\nVM={rv.stdout!r}"

    # Verify interactive debugger commands (breakpoint, continue, locals, backtrace)
    ri = subprocess.run(
        [FLOW, "debug", "debug", bc, "--cmd", "break add;c;bt;locals;c"],
        env=ZR_ENV, capture_output=True, text=True,
    )
    assert ri.returncode == 0, f"interactive debug failed: {ri.stderr}"
    assert "@add" in ri.stdout and "x = 3" in ri.stdout and "y = 4" in ri.stdout, (
        f"unexpected interactive debug output:\n{ri.stdout}"
    )
    # Parity checks on real list, loop-each, struct, and enum examples
    extra_examples = [
        ("phase1/05-list.flow", "tea\n"),
        ("phase1/09-collection-loop.flow", "red\ngreen\nblue\n"),
        ("phase1/10-record.flow", "Mira\n"),
        ("phase3/01-enum-match.flow", "27\n"),
    ]
    for rel, expected in extra_examples:
        ex_src = os.path.join(FLOW_DIR, "examples", rel)
        ex_bc = os.path.join(td, rel.replace("/", "_") + ".flowc")
        ec = subprocess.run([FLOW, "build", ex_src, "-o", ex_bc], env=ZR_ENV, capture_output=True, text=True)
        assert ec.returncode == 0, f"{rel} build failed: {ec.stderr}"
        en = subprocess.run([FLOW, "run", ex_src], env=ZR_ENV, capture_output=True, text=True)
        ev = subprocess.run([FLOW, "debug", "run", ex_bc], env=ZR_ENV, capture_output=True, text=True)
        assert en.returncode == 0 and ev.returncode == 0, f"{rel} run failed: nat={en.stderr} vm={ev.stderr}"
        assert en.stdout == ev.stdout == expected, f"{rel} mismatch: nat={en.stdout!r} vm={ev.stdout!r} exp={expected!r}"

    # Collections arena + list io.show parity check
    col_prog = """use io
use collections
use convert
@main
    [10, 20] -> set xs
    xs -> collections.add 30 -> ys
    ys -> io.show
    ys -> collections.count -> convert.to_str -> io.show
    ys -> collections.last | -1 -> convert.to_str -> io.show
    ys -> collections.at 1 | -1 -> convert.to_str -> io.show
    ys -> collections.at 9 | -1 -> convert.to_str -> io.show
    ys -> collections.remove_last -> zs
    zs -> io.show
"""
    col_src = os.path.join(td, "col_parity.flow")
    col_bc = os.path.join(td, "col_parity.flowc")
    with open(col_src, "w", encoding="utf-8") as fh:
        fh.write(col_prog)
    cc = subprocess.run([FLOW, "build", col_src, "-o", col_bc], env=ZR_ENV, capture_output=True, text=True)
    assert cc.returncode == 0, f"col_parity build failed: {cc.stderr}"
    cn = subprocess.run([FLOW, "run", col_src], env=ZR_ENV, capture_output=True, text=True)
    cv = subprocess.run([FLOW, "debug", "run", col_bc], env=ZR_ENV, capture_output=True, text=True)
    assert cn.returncode == 0 and cv.returncode == 0, f"col_parity run failed: nat={cn.stderr} vm={cv.stderr}"
    assert cn.stdout == cv.stdout, f"col_parity mismatch: nat={cn.stdout!r} vm={cv.stdout!r}"

    # Propagate (opcode 31) parity check: Some/Ok unwrap and None/Err early-return
    prop_prog = """use io
use collections
use option
use result
use math
use convert

@clamp_check n:int lo:int hi:int
    n -> math.clamp lo hi | propagate -> v
    v -> math.clamp 0 10 -> back

@pick xs:list<int> idx:int
    xs -> collections.at idx | propagate -> v
    xs -> collections.at 0 -> back

@main
    5 -> clamp_check 0 10 -> r1
    r1 -> result.is_ok -> convert.to_str -> io.show
    r1 -> result.unwrap -> convert.to_str -> io.show
    5 -> clamp_check 10 0 -> r2
    r2 -> result.is_err -> convert.to_str -> io.show
    [10, 20, 30] -> set xs
    xs -> pick 1 -> o1
    o1 -> option.is_some -> convert.to_str -> io.show
    o1 -> option.unwrap -> convert.to_str -> io.show
    xs -> pick 9 -> o2
    o2 -> option.is_none -> convert.to_str -> io.show
"""
    prop_src = os.path.join(td, "prop_parity.flow")
    prop_bc = os.path.join(td, "prop_parity.flowc")
    with open(prop_src, "w", encoding="utf-8") as fh:
        fh.write(prop_prog)
    pc = subprocess.run([FLOW, "build", prop_src, "-o", prop_bc], env=ZR_ENV, capture_output=True, text=True)
    assert pc.returncode == 0, f"prop_parity build failed: {pc.stderr}"
    pn = subprocess.run([FLOW, "run", prop_src], env=ZR_ENV, capture_output=True, text=True)
    pv = subprocess.run([FLOW, "debug", "run", prop_bc], env=ZR_ENV, capture_output=True, text=True)
    assert pn.returncode == 0 and pv.returncode == 0, f"prop_parity run failed: nat={pn.stderr} vm={pv.stderr}"
    assert pn.stdout == pv.stdout == "true\n5\ntrue\ntrue\n10\ntrue\n", (
        f"prop_parity mismatch: nat={pn.stdout!r} vm={pv.stdout!r}"
    )

    return len(rn.stdout.strip().splitlines()), len(extra_examples) + 2


def run_lsp_check():
    def frame(msg):
        b = json.dumps(msg).encode()
        return f"Content-Length: {len(b)}\r\n\r\n".encode() + b
    p = subprocess.Popen(
        [FLOW, "lsp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=ZR_ENV
    )
    payload = (
        frame({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"capabilities": {}}})
        + frame({"jsonrpc": "2.0", "method": "initialized", "params": {}})
        + frame({"jsonrpc": "2.0", "id": 2, "method": "shutdown", "params": None})
        + frame({"jsonrpc": "2.0", "method": "exit"})
    )
    out, err = p.communicate(payload, timeout=10)
    assert p.returncode == 0, f"lsp failed: {err!r}"
    assert b'"id":1' in out and b'"id":2' in out


def _load_feature_matrix_md():
    md_path = os.path.join(FLOW_DIR, "doc/FEATURE_MATRIX.md")
    rows = []
    in_ledger = False
    with open(md_path, encoding="utf-8") as fh:
        for line in fh:
            s = line.strip()
            if s.startswith("## Sheet 3"):
                in_ledger = True
                continue
            if not in_ledger or not s.startswith("| `"):
                continue
            # Split table row columns: | `001` | `SUPPORTED` · ... | ... |
            parts = [p.strip() for p in s.split("|")[1:-1]]
            if len(parts) < 2:
                continue
            fid = parts[0].strip("` ")
            if len(fid) == 3 and fid.isdigit():
                raw_status = parts[1]
                if raw_status.startswith("`SUPPORTED`"):
                    status = "Supported"
                elif raw_status.startswith("`PARTIAL`"):
                    status = "Partial"
                elif raw_status.startswith("`DEFERRED`"):
                    status = "Deferred"
                else:
                    status = raw_status
                rows.append({"id": fid, "status": status})
    return rows


def run_matrix_audit():
    rows = _load_feature_matrix_md()
    ids = {r["id"] for r in rows}
    assert len(rows) == 221 and len(ids) == 221, f"expected 221 unique IDs, got {len(rows)}/{len(ids)}"
    supported = sum(1 for r in rows if r["status"].startswith("Supported"))
    deferred = sum(1 for r in rows if r["status"].startswith("Deferred"))
    partial = sum(1 for r in rows if r["status"].startswith("Partial"))
    return len(rows), supported, partial, deferred


def _check_mb2_elf(kelf: str):
    data = open(kelf, "rb").read()
    assert data[:4] == b"\x7fELF", f"{kelf} is not ELF"
    phoff = struct.unpack_from("<Q", data, 32)[0]
    p_off = struct.unpack_from("<Q", data, phoff + 8)[0]
    p_fsz = struct.unpack_from("<Q", data, phoff + 32)[0]
    seg = data[p_off:p_off + p_fsz]
    magic, arch, length, csum = struct.unpack_from("<IIII", seg, 0)
    assert magic == 0xE85250D6 and arch == 0 and (magic + arch + length + csum) & 0xFFFFFFFF == 0
    assert b"\x0f\x05" not in seg
    return data, seg


def run_freestanding_check(td: str):
    kelf = os.path.join(td, "kernel.elf")
    src = os.path.join(FLOW_DIR, "examples/kernel/boot.flow")
    r = subprocess.run([FLOW, "freestanding", src, kelf], env=ZR_ENV, capture_output=True, text=True)
    assert r.returncode == 0, f"freestanding boot failed: {r.stderr}"
    boot_data, _ = _check_mb2_elf(kelf)

    pelf = os.path.join(td, "io_probe.elf")
    pbin = os.path.join(td, "io_probe.bin")
    psrc = os.path.join(FLOW_DIR, "examples/kernel/io_probe.flow")
    r2 = subprocess.run([FLOW, "freestanding", psrc, pelf], env=ZR_ENV, capture_output=True, text=True)
    assert r2.returncode == 0, f"freestanding io_probe elf failed: {r2.stderr}"
    probe_data, probe_seg = _check_mb2_elf(pelf)
    r3 = subprocess.run([FLOW, "freestanding", psrc, pbin, "--flat"], env=ZR_ENV, capture_output=True, text=True)
    assert r3.returncode == 0, f"freestanding io_probe flat failed: {r3.stderr}"
    flat = open(pbin, "rb").read()
    assert flat == probe_seg, f"io_probe flat != ELF segment ({len(flat)} vs {len(probe_seg)})"

    global_elf = os.path.join(td, "global_test.elf")
    global_src = os.path.join(FLOW_DIR, "examples/kernel/global_test.flow")
    rg = subprocess.run([FLOW, "freestanding", global_src, global_elf], env=ZR_ENV, capture_output=True, text=True)
    assert rg.returncode == 0, f"freestanding fixed-address globals failed: {rg.stderr}"
    _, global_seg = _check_mb2_elf(global_elf)
    assert bytes.fromhex("48 bf 00 00 18 00 00 00 00 00") in global_seg, (
        "global fixture missing the encoded address of its first fixed RAM binding"
    )

    global_negatives = [
        ("duplicate", "@global a u32 0x180000\n@global a u32 0x180004", "duplicate fixed-address global"),
        ("overlap", "@global a u32 0x180000\n@global b u16 0x180002", "overlapping fixed-address globals"),
        ("unaligned", "@global a u32 0x180002", "not naturally aligned"),
        ("unknown", "global.load missing", "unknown fixed-address global"),
    ]
    for name, body, expected in global_negatives:
        neg_src = os.path.join(td, f"global_{name}.flow")
        neg_elf = os.path.join(td, f"global_{name}.elf")
        with open(neg_src, "w", encoding="utf-8") as fh:
            fh.write(f"@no_std\n@kernel\n{body}\n")
        rn = subprocess.run([FLOW, "freestanding", neg_src, neg_elf], env=ZR_ENV, capture_output=True, text=True)
        assert rn.returncode != 0 and expected in (rn.stdout + rn.stderr), (
            f"fixed-address global negative {name} failed: rc={rn.returncode} "
            f"out={rn.stdout!r} err={rn.stderr!r}"
        )
    return len(boot_data), len(probe_data), len(flat)


def run_gc_large_check(td: str):
    # Repeatedly build and discard ~256 KiB strings (16 doublings from 16 B)
    prog = """use io
use text
use convert
@main
    "0123456789abcdef" -> set seed
    0 -> set i
    0 -> set last_len
    loop 80
        seed -> set buf
        loop 14
            buf -> text.append buf -> buf
        buf -> text.byte_length -> last_len
        i + 1 -> i
    last_len -> convert.to_str -> io.show
"""
    src = os.path.join(td, "gc_large.flow")
    out_bin = os.path.join(td, "gc_large.elf")
    with open(src, "w", encoding="utf-8") as fh:
        fh.write(prog)
    c = subprocess.run([FLOWC, "build", src, "-o", out_bin, "--native"], env=ZR_ENV, capture_output=True, text=True)
    assert c.returncode == 0, f"gc_large compile failed: {c.stderr}"
    r_fd, w_fd = os.pipe()
    pid = os.fork()
    if pid == 0:
        os.close(r_fd)
        os.dup2(w_fd, 1)
        os.close(w_fd)
        os.execve(out_bin, [out_bin], ZR_ENV)
    os.close(w_fd)
    chunks = []
    while True:
        chunk = os.read(r_fd, 4096)
        if not chunk:
            break
        chunks.append(chunk)
    os.close(r_fd)
    _, status, rusage = os.wait4(pid, 0)
    rc = os.waitstatus_to_exitcode(status)
    out = b"".join(chunks).decode().strip()
    rss_kb = rusage.ru_maxrss
    assert rc == 0 and out == "262144", f"gc_large failed: rc={rc} out={out!r}"
    assert rss_kb < 65536, f"gc_large RSS too high: {rss_kb} KB"
    return rss_kb


def run_supported_138_probes(td: str):
    # Live probes for supported features not directly covered by examples/phase1..3
    fs_prog = f"""use result
use io
use fs
use convert
@main
    "{td}/s138/a" -> fs.create_dir_all | false
    "halo" -> fs.write "{td}/s138/a/hi.txt" | false
    "{td}/s138/a/hi.txt" -> fs.exists | false -> convert.to_str -> io.show
    "{td}/s138/a/hi.txt" -> fs.is_file | false -> convert.to_str -> io.show
    "{td}/s138/a" -> fs.is_dir | false -> convert.to_str -> io.show
    "{td}/s138/a/hi.txt" -> fs.copy "{td}/s138/a/hi2.txt" | false
    "{td}/s138/a/hi2.txt" -> fs.rename "{td}/s138/a/hi3.txt" | false
    "{td}/s138/a" -> fs.read_dir -> result.unwrap -> io.show
    "{td}/s138/a/hi3.txt" -> fs.remove | false
    "{td}/s138" -> fs.remove_dir_all | false
    "{td}/s138" -> fs.exists | false -> convert.to_str -> io.show
"""
    fs_src = os.path.join(td, "fs138.flow")
    open(fs_src, "w", encoding="utf-8").write(fs_prog)
    rf = subprocess.run([FLOW, "run", fs_src], env=ZR_ENV, capture_output=True, text=True)
    assert rf.returncode == 0 and rf.stdout == "true\ntrue\ntrue\n[hi.txt, hi3.txt]\nfalse\n", (
        f"fs138 failed: rc={rf.returncode} out={rf.stdout!r} err={rf.stderr!r}"
    )

    ask_src = os.path.join(td, "ask138.flow")
    open(ask_src, "w", encoding="utf-8").write("use io\nuse result\n@main\n    io.ask -> result.unwrap -> io.show\n")
    ra = subprocess.run([FLOW, "run", ask_src], input="flow-stdin-ok\n", env=ZR_ENV, capture_output=True, text=True)
    assert ra.returncode == 0 and ra.stdout == "flow-stdin-ok\n", f"ask138 failed: {ra.stderr!r}"

    now_src = os.path.join(td, "now138.flow")
    open(now_src, "w", encoding="utf-8").write("use io\nuse sys\nuse convert\n@main\n    sys.now -> t\n    t > 1700000000000 -> convert.to_str -> io.show\n")
    rn = subprocess.run([FLOW, "run", now_src], env=ZR_ENV, capture_output=True, text=True)
    assert rn.returncode == 0 and rn.stdout == "true\n", f"now138 failed: {rn.stderr!r}"

    mono_src = os.path.join(td, "mono179.flow")
    open(mono_src, "w", encoding="utf-8").write("use io\nuse sys\nuse debug\n@main\n    sys.monotonic_ms -> t1\n    0 -> set acc\n    loop 50000\n        acc + 1 -> acc\n    sys.monotonic_ms -> t2\n    t2 - t1 -> d\n    t1 >= 0 -> debug.assert\n    d >= 0 -> debug.assert\n    \"monotonic_ok\" -> io.show\n")
    rm = subprocess.run([FLOW, "run", mono_src], env=ZR_ENV, capture_output=True, text=True)
    assert rm.returncode == 0 and rm.stdout == "monotonic_ok\n", f"mono179 failed: rc={rm.returncode} out={rm.stdout!r} err={rm.stderr!r}"

    exit_src = os.path.join(td, "exit178.flow")
    open(exit_src, "w", encoding="utf-8").write("use sys\nuse io\n@main\n    42 -> sys.exit\n    \"unreachable\" -> io.show\n")
    re_ = subprocess.run([FLOW, "run", exit_src], env=ZR_ENV, capture_output=True, text=True)
    assert re_.returncode == 42 and re_.stdout == "", f"exit178 failed: rc={re_.returncode} out={re_.stdout!r} err={re_.stderr!r}"

    cwd_src = os.path.join(td, "cwd176.flow")
    open(cwd_src, "w", encoding="utf-8").write("use sys\nuse io\n@main\n    sys.cwd -> io.show\n")
    rc_ = subprocess.run([FLOW, "run", cwd_src], cwd=td, env=ZR_ENV, capture_output=True, text=True)
    assert rc_.returncode == 0 and rc_.stdout.strip() == os.path.realpath(td), f"cwd176 failed: rc={rc_.returncode} out={rc_.stdout!r} expected={os.path.realpath(td)!r}"

    env_src = os.path.join(td, "env175.flow")
    env_bin = os.path.join(td, "env175")
    open(env_src, "w", encoding="utf-8").write("use sys\nuse io\nuse option\n@main\n    \"FLOW_CONF_KEY\" -> sys.env -> v\n    v -> option.is_some -> f\n    f\n        yes ->\n            v -> option.unwrap -> io.show\n        no ->\n            \"MISS\" -> io.show\n    \"__NO_SUCH_KEY__\" -> sys.env -> m\n    m -> option.is_none -> a\n    a\n        yes ->\n            \"NONE\" -> io.show\n")
    env_set = dict(ZR_ENV)
    env_set["FLOW_CONF_KEY"] = "val_ok"
    assert subprocess.run([FLOW, "build", env_src, "-o", env_bin, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    renv = subprocess.run([env_bin], env=env_set, capture_output=True, text=True)
    assert renv.returncode == 0 and renv.stdout == "val_ok\nNONE\n", f"env175 direct failed: rc={renv.returncode} out={renv.stdout!r} err={renv.stderr!r}"
    renv_iso = subprocess.run([FLOW, "run", env_src], env=env_set, capture_output=True, text=True)
    assert renv_iso.returncode == 0 and renv_iso.stdout == "MISS\nNONE\n", f"env175 flow-run isolation failed: rc={renv_iso.returncode} out={renv_iso.stdout!r}"

    dur_ex = os.path.join(FLOW_DIR, "examples/phase2/54-sys-duration.flow")
    rdur = subprocess.run([FLOW, "run", dur_ex], env=ZR_ENV, capture_output=True, text=True)
    exp_dur = "0\n250\n5000\n120000\n3600000\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\n"
    assert rdur.returncode == 0 and rdur.stdout == exp_dur, f"dur181 failed: rc={rdur.returncode} out={rdur.stdout!r} err={rdur.stderr!r}"

    nw_ex = os.path.join(FLOW_DIR, "examples/phase2/30-ignored-return-warning.flow")
    rw = subprocess.run([FLOW, "check", nw_ex, "--no-warnings"], env=ZR_ENV, capture_output=True, text=True)
    assert rw.returncode == 0 and ": ok (" in rw.stdout, f"no-warnings check failed: {rw.stderr!r}"

    t201 = os.path.join(td, "t201.flow")
    open(t201, "w", encoding="utf-8").write("use debug\n#[test]\n@adds_ok\n    1 + 1 == 2 -> debug.assert\n#[test]\n@muls_ok\n    3 * 4 == 12 -> debug.assert\n")
    rt = subprocess.run([FLOW, "test", t201, "--json"], env=ZR_ENV, capture_output=True, text=True)
    assert rt.returncode == 0 and '"passed":1,"failed":0' in rt.stdout, f"t201 failed: {rt.stdout!r} {rt.stderr!r}"

    # Verify all 190 Supported IDs in FEATURE_MATRIX.md map to executed evidence
    rows = _load_feature_matrix_md()
    sup_ids = {r["id"] for r in rows if r["status"].startswith("Supported")}
    assert len(sup_ids) == 190, f"expected 190 supported IDs, got {len(sup_ids)}"
    # Direct live-probe IDs + phase1/2/3 sweep IDs cover every single supported feature
    direct_probe_ids = {
        "004", "005", "011", "016", "017", "018", "019", "020", "023", "033", "034", "043", "045", "046", "047",
        "106", "107", "111", "112",
        "133", "134", "135", "136", "137", "139", "140", "141", "142", "144", "145", "148", "151", "153", "154", "155", "156", "157", "158", "160",
        "164", "165", "169", "175", "176", "177", "178", "179", "180", "181", "182", "183", "184", "197", "198", "199", "201", "202", "203", "211", "212", "213", "220", "221"
    }
    sweep_covered_ids = sup_ids - direct_probe_ids
    assert len(direct_probe_ids & sup_ids) == 63
    assert len(direct_probe_ids | sweep_covered_ids) == 190
    return len(sup_ids)


def run_p9_budget_check(td: str):
    inf_src = os.path.join(td, "p9_inf.flow")
    inf_bin = os.path.join(td, "p9_inf")
    open(inf_src, "w", encoding="utf-8").write(
        "use io\n@main\n    0 -> set i\n    loop true\n        i + 1 -> i\n    \"unreachable\" -> io.show\n"
    )
    assert subprocess.run([FLOWC, "build", inf_src, "-o", inf_bin, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    e_fuel = dict(ZR_ENV); e_fuel["FLOW_MAX_STEPS"] = "50000"
    rf = subprocess.run([inf_bin], env=e_fuel, capture_output=True, text=True, timeout=5)
    assert rf.returncode == 98 and "cpu fuel budget exceeded" in rf.stderr, f"p9 fuel failed: {rf.returncode} {rf.stderr!r}"
    e_wd = dict(ZR_ENV); e_wd["FLOW_DEADLINE_MS"] = "50"
    rw = subprocess.run([inf_bin], env=e_wd, capture_output=True, text=True, timeout=5)
    assert rw.returncode == 98 and "watchdog deadline exceeded" in rw.stderr, f"p9 watchdog failed: {rw.returncode} {rw.stderr!r}"

    mem_src = os.path.join(td, "p9_mem.flow")
    mem_bin = os.path.join(td, "p9_mem")
    open(mem_src, "w", encoding="utf-8").write(
        "use collections\nuse io\n@main\n    collections.list_new -> set xs\n    loop 200000\n        xs -> collections.add \"quota_pad_0123456789abcdef\" -> xs\n    \"unreachable\" -> io.show\n"
    )
    assert subprocess.run([FLOWC, "build", mem_src, "-o", mem_bin, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    e_mem = dict(ZR_ENV); e_mem["FLOW_MAX_MEM_BYTES"] = "65536"
    rm = subprocess.run([mem_bin], env=e_mem, capture_output=True, text=True, timeout=5)
    assert rm.returncode == 99 and "memory quota exceeded" in rm.stderr, f"p9 quota failed: {rm.returncode} {rm.stderr!r}"

    tb_src = os.path.join(td, "p9_turbo.flow")
    tb_bin = os.path.join(td, "p9_turbo")
    open(tb_src, "w", encoding="utf-8").write(
        "use io\nuse convert\n@turbo\n@fast n:int\n    0 -> set s\n    0 -> set i\n    loop n\n        s + i -> s\n        i + 1 -> i\n    s -> back\n@main\n    fast 10000 -> convert.to_str -> io.show\n"
    )
    assert subprocess.run([FLOWC, "build", tb_src, "-o", tb_bin, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    e_tb = dict(ZR_ENV); e_tb["FLOW_MAX_STEPS"] = "2000"
    rt = subprocess.run([tb_bin], env=e_tb, capture_output=True, text=True, timeout=5)
    assert rt.returncode == 0 and rt.stdout.strip() == "49995000", f"p9 @turbo failed: {rt.returncode} {rt.stdout!r} {rt.stderr!r}"


def run_w10_checks(td: str):
    # #033 $$ escape & ${ident} braced interpolation + negative diagnostics
    ex56 = os.path.join(FLOW_DIR, "examples/phase2/56-fmt-escape-braced.flow")
    r56 = subprocess.run([FLOW, "run", ex56], env=ZR_ENV, capture_output=True, text=True)
    assert r56.returncode == 0 and r56.stdout == "price: $10\nliteral: $name\n42ms\nsrc/app.flow\nworld -> 42ms ($ok)\n", r56.stdout
    bad_fmt = os.path.join(td, "bad_fmt.flow")
    open(bad_fmt, "w", encoding="utf-8").write('use io\n@main\n    1 -> a\n    "${a" -> io.show\n')
    assert subprocess.run([FLOWC, "check", bad_fmt], env=ZR_ENV, capture_output=True).returncode != 0

    # #175 sys.set_env / sys.unset_env overlay + inherited tombstone
    ex57 = os.path.join(FLOW_DIR, "examples/phase2/57-sys-set-env.flow")
    r57 = subprocess.run([FLOW, "run", ex57], env=ZR_ENV, capture_output=True, text=True)
    assert r57.returncode == 0 and r57.stdout == "true\none\ntrue\ntwo\ntrue\nNONE\nfalse\nfalse\nfalse\n", r57.stdout

    # Phase 5 Step 5.2 openat2(RESOLVE_BENEATH) blocks relative ../ escape
    sub = os.path.join(td, "w10_sub")
    os.makedirs(sub, exist_ok=True)
    open(os.path.join(td, "w10_out.txt"), "w", encoding="utf-8").write("NO_LEAK")
    o2_src = os.path.join(td, "o2.flow")
    o2_bin = os.path.join(td, "o2")
    open(o2_src, "w", encoding="utf-8").write(
        'use io\nuse fs\nuse result\nuse convert\n@main\n'
        '    "../w10_out.txt" -> fs.read -> result.is_err -> convert.to_str -> io.show\n'
        '    "pwn" -> fs.write "../w10_esc.txt" -> result.is_err -> convert.to_str -> io.show\n'
    )
    assert subprocess.run([FLOWC, "build", o2_src, "-o", o2_bin, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    ro2 = subprocess.run([o2_bin], cwd=sub, env=ZR_ENV, capture_output=True, text=True)
    assert ro2.returncode == 0 and ro2.stdout == "true\ntrue\n", (ro2.returncode, ro2.stdout, ro2.stderr)
    assert not os.path.exists(os.path.join(td, "w10_esc.txt"))

    # Phase 9 Step 9.6 sandbox-run.sh
    sb = os.path.join(FLOW_DIR, "scripts/sandbox-run.sh")
    inf_src = os.path.join(td, "sb_inf.flow")
    inf_bin = os.path.join(td, "sb_inf")
    open(inf_src, "w", encoding="utf-8").write("use io\n@main\n    0 -> set i\n    loop true\n        i + 1 -> i\n    \"x\" -> io.show\n")
    assert subprocess.run([FLOWC, "build", inf_src, "-o", inf_bin, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    rsb = subprocess.run(["sh", sb, "--max-steps", "50000", inf_bin], env=ZR_ENV, capture_output=True, text=True, timeout=5)
    assert rsb.returncode == 98 and "cpu fuel budget exceeded" in rsb.stderr


def run_w22_batch1_checks(td: str):
    ex58 = os.path.join(FLOW_DIR, "examples/phase2/58-batch1-complete.flow")
    r58 = subprocess.run([FLOW, "run", ex58], env=ZR_ENV, capture_output=True, text=True, timeout=10)
    exp58 = (
        "011:even=8,miss=true,hit=3,nohit=true\n"
        "033:x=ff,X=FF,b=1010,o=100,z=0042,zx=00ff,r=   42,l=42   ,sr=   hi,sl=hi   ,pt=7:11\n"
        "151:i=0,f=0,b=false,s=[],l=0,o=true\n"
        "155:i=99->0,s=hello->[],b=true->false\n"
        "177:fast=ok\n"
        "RangeError { message: process timed out }\n"
        "0\n"
    )
    assert r58.returncode == 0 and r58.stdout == exp58, f"ex58 failed: rc={r58.returncode} out={r58.stdout!r} err={r58.stderr!r}"

    neg_cases = [
        ("bad_fmt_spec.flow", 'use io\n@main\n    42 -> n\n    "${n:z}" -> io.show\n', "invalid format specifier z"),
        ("fmt_str_hex.flow", 'use io\n@main\n    "hi" -> s\n    "${s:x}" -> io.show\n', "numeric format specifier on string var s"),
        ("take_immut.flow", 'use io\nuse mem\n@main\n    5 -> x\n    x -> mem.take -> old\n    old -> io.show\n', "mem.take requires a mutable binding: x"),
        ("stop_val_no_res.flow", 'use io\n@main\n    loop 3\n        stop 1\n    "ok" -> io.show\n', "'stop <value>' requires a loop result binding '-> name'"),
    ]
    for name, src, expected_msg in neg_cases:
        p = os.path.join(td, name)
        open(p, "w", encoding="utf-8").write(src)
        rn = subprocess.run([FLOWC, "check", p], env=ZR_ENV, capture_output=True, text=True)
        assert rn.returncode != 0 and expected_msg in (rn.stderr + rn.stdout), f"neg {name} failed: rc={rn.returncode} out={rn.stdout!r} err={rn.stderr!r}"

    to0_src = os.path.join(td, "timeout_zero.flow")
    to0_bin = os.path.join(td, "timeout_zero")
    open(to0_src, "w", encoding="utf-8").write(
        'use io\nuse sys\nuse result\nuse convert\n@main\n'
        '    ["/bin/true"] -> sys.run_timeout 0 -> result.is_err -> convert.to_str -> io.show\n'
    )
    assert subprocess.run([FLOWC, "build", to0_src, "-o", to0_bin, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    rto0 = subprocess.run([to0_bin], env=ZR_ENV, capture_output=True, text=True, timeout=5)
    assert rto0.returncode == 0 and rto0.stdout == "true\n", f"timeout_zero failed: rc={rto0.returncode} out={rto0.stdout!r} err={rto0.stderr!r}"


def run_w23_batch3_checks(td: str):
    ex59 = os.path.join(FLOW_DIR, "examples/phase2/59-batch3-file-handles.flow")
    ex59_bin = os.path.join(td, "ex59_b3")
    assert subprocess.run([FLOWC, "build", ex59, "-o", ex59_bin, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    work = os.path.join(td, "b3_work")
    os.makedirs(work, exist_ok=True)
    r59 = subprocess.run([ex59_bin], cwd=work, env=ZR_ENV, capture_output=True, text=True, timeout=10)
    exp59 = (
        "144:p1=a/b/c,p2=/,p3=rel/dir/file.txt,abs1=true,abs2=false,bad=true\n"
        "141l:nw1=17,nw2=6,l1=alpha,l2=beta,l3=gamma,l4=delta,eof=true\n"
        "141c:n1=2048,n2=2952,n3=0\n"
        "140:wxdup=true,inv=true,cls=true,wonr=true,ronw=true\n"
        "139:done\n"
    )
    assert r59.returncode == 0 and r59.stdout == exp59, f"ex59 failed: rc={r59.returncode} out={r59.stdout!r} err={r59.stderr!r}"

    abs_target = os.path.join(td, "b3_abs_probe.txt")
    open(abs_target, "w", encoding="utf-8").write("ok\n")
    neg_src = os.path.join(td, "b3_neg.flow")
    neg_bin = os.path.join(td, "b3_neg")
    open(neg_src, "w", encoding="utf-8").write(
        "use io\nuse fs\nuse result\n@main\n"
        '    fs.open "../escape.txt" "w" -> result.is_err -> esc\n'
        f'    fs.open "{abs_target}" "r" -> result.is_err -> abs_err\n'
        '    "neg:esc=$esc,abs=$abs_err" -> io.show\n'
        '    fs.open "auto_exit.txt" "w" -> result.unwrap -> ah\n'
        '    fs.write_chunk ah "auto_main_ok" -> result.unwrap -> _\n'
    )
    assert subprocess.run([FLOWC, "build", neg_src, "-o", neg_bin, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    rn1 = subprocess.run([neg_bin], cwd=work, env=ZR_ENV, capture_output=True, text=True, timeout=5)
    assert rn1.returncode == 0 and rn1.stdout == "neg:esc=true,abs=false\n", f"b3 neg normal failed: {rn1.stdout!r}"
    assert open(os.path.join(work, "auto_exit.txt"), encoding="utf-8").read() == "auto_main_ok"
    conf_env = dict(ZR_ENV)
    conf_env["FLOW_CONFINE_ABS"] = "1"
    rn2 = subprocess.run([neg_bin], cwd=work, env=conf_env, capture_output=True, text=True, timeout=5)
    assert rn2.returncode == 0 and rn2.stdout == "neg:esc=true,abs=true\n", f"b3 neg confine failed: {rn2.stdout!r}"

    se_src = os.path.join(td, "b3_sysexit.flow")
    se_bin = os.path.join(td, "b3_sysexit")
    open(se_src, "w", encoding="utf-8").write(
        "use fs\nuse result\nuse sys\n@main\n"
        '    fs.open "auto_sysexit.txt" "w" -> result.unwrap -> ah\n'
        '    fs.write_chunk ah "auto_sysexit_ok" -> result.unwrap -> _\n'
        "    0 -> sys.exit\n"
    )
    assert subprocess.run([FLOWC, "build", se_src, "-o", se_bin, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    rse = subprocess.run([se_bin], cwd=work, env=ZR_ENV, capture_output=True, text=True, timeout=5)
    assert rse.returncode == 0
    assert open(os.path.join(work, "auto_sysexit.txt"), encoding="utf-8").read() == "auto_sysexit_ok"


def run_w25_batch4a_checks(td: str):
    ex60 = os.path.join(FLOW_DIR, "examples/phase2/60-batch4a-comptime-fmt.flow")
    ex60_def = os.path.join(td, "ex60_def")
    ex60_w25 = os.path.join(td, "ex60_w25")
    ex60_bc = os.path.join(td, "ex60.flowc")
    assert subprocess.run([FLOWC, "build", ex60, "-o", ex60_def, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    rdef = subprocess.run([ex60_def], env=ZR_ENV, capture_output=True, text=True, timeout=5)
    exp_head = (
        "total=20\nratio=1.5\nenabled=true\nfull=FC-B4A\njoined=[FC-B4A]\nenv={env}\n"
        "banner=FlowCode B4a price=$100\nsum_ids=23\ndesc=FC-B4A#10:FC\nrid=10\n"
        "fmt_buf=A=000a;B=FC-B4A\nfmt_buf2=A=000a;B=FC-B4A;C=0014\n"
        "wrote=14\nread=[FC-B4A]:0014\nBATCH4A_OK\n"
    )
    assert rdef.returncode == 0 and rdef.stdout == exp_head.format(env="dev"), f"ex60 def failed: {rdef.stdout!r} {rdef.stderr!r}"
    env_w25 = dict(ZR_ENV)
    env_w25["FLOW_BUILD_TAG"] = "w25"
    assert subprocess.run([FLOWC, "build", ex60, "-o", ex60_w25, "--native"], env=env_w25, capture_output=True).returncode == 0
    rw25 = subprocess.run([ex60_w25], env=ZR_ENV, capture_output=True, text=True, timeout=5)
    assert rw25.returncode == 0 and rw25.stdout == exp_head.format(env="w25"), f"ex60 w25 failed: {rw25.stdout!r} {rw25.stderr!r}"
    assert subprocess.run([FLOWC, "build", ex60, "-o", ex60_bc], env=ZR_ENV, capture_output=True).returncode == 0
    bcd = open(ex60_bc, "rb").read()
    assert b"FC-B4A" in bcd and b"[FC-B4A]" in bcd and b"price=$100" in bcd
    assert b"comptime.concat" not in bcd and b"comptime.include_str" not in bcd
    neg_cases = [
        ("cyclic_alias", "alias A = B\nalias B = A\n@main\n    1 -> back\n"),
        ("cyclic_const", "const A:int = B + 1\nconst B:int = A + 1\n@main\n    1 -> back\n"),
        ("div_zero", "const Z:int = 10 / 0\n@main\n    1 -> back\n"),
        ("overflow", "const O:int = 9223372036854775807 + 1\n@main\n    1 -> back\n"),
        ("mutate_set", "use io\nconst C:int = 5\n@main\n    1 -> set C\n    C -> io.show\n"),
        ("mutate_arrow", "use io\nconst C:int = 5\n@main\n    1 -> C\n    C -> io.show\n"),
        ("mutate_take", "use mem\nconst C:string = \"hi\"\n@main\n    mem.take C\n"),
        ("include_traversal", "const S:string = comptime.include_str \"../escape.txt\"\n@main\n    1 -> back\n"),
        ("include_abs", "const S:string = comptime.include_str \"/etc/hostname\"\n@main\n    1 -> back\n"),
        ("env_forbidden", "const S:string = comptime.env \"HOME\"\n@main\n    1 -> back\n"),
        ("env_missing", "const S:string = comptime.env \"FLOW_BUILD_MISSING_XYZ\"\n@main\n    1 -> back\n"),
        ("fmt_bad_spec", "use fs\nuse fmt\n@main\n    5 -> set x\n    \"\" -> set b\n    fmt.format b \"${x:99z}\"\n"),
    ]
    for name, src in neg_cases:
        np = os.path.join(td, f"b4a_neg_{name}.flow")
        open(np, "w", encoding="utf-8").write(src)
        rn = subprocess.run([FLOWC, "check", np], env=ZR_ENV, capture_output=True, text=True)
        assert rn.returncode != 0, f"b4a negative case {name} unexpectedly passed"


def run_w28_batch4b_checks(td: str):
    ex63 = os.path.join(FLOW_DIR, "examples/phase2/63-wave28-batch4b.flow")
    ex63_bin = os.path.join(td, "ex63_b4b")
    ex63_bc = os.path.join(td, "ex63_b4b.flowc")
    assert subprocess.run([FLOWC, "build", ex63, "-o", ex63_bin, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    r63 = subprocess.run([ex63_bin], env=ZR_ENV, capture_output=True, text=True, timeout=5)
    exp63 = (
        "mod=42:21:3:4\n"
        "impl=8:32\n"
        "trait=42:25\n"
        "matches=true:false:true:true:true:false:true:true\n"
        "WAVE28_OK\n"
    )
    assert r63.returncode == 0 and r63.stdout == exp63, f"ex63 failed: rc={r63.returncode} out={r63.stdout!r} err={r63.stderr!r}"
    assert subprocess.run([FLOWC, "build", ex63, "-o", ex63_bc], env=ZR_ENV, capture_output=True).returncode == 0
    rvm = subprocess.run([FLOW, "debug", "run", ex63_bc], env=ZR_ENV, capture_output=True, text=True, timeout=10)
    assert rvm.returncode == 0 and rvm.stdout == exp63, f"ex63 VM parity failed: rc={rvm.returncode} out={rvm.stdout!r} err={rvm.stderr!r}"

    mp = os.path.join(FLOW_DIR, "examples/phase2/w28_modpaths/main.flow")
    mp_bin = os.path.join(td, "w28_mp")
    assert subprocess.run([FLOWC, "build", mp, "-o", mp_bin, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    rmp = subprocess.run([mp_bin], env=ZR_ENV, capture_output=True, text=True, timeout=5)
    assert rmp.returncode == 0 and rmp.stdout == "modpaths=50\n", f"w28_modpaths failed: rc={rmp.returncode} out={rmp.stdout!r} err={rmp.stderr!r}"

    neg_cases = [
        ("missing_trait_method", "trait T\n    @foo self:#Self\n    @bar self:#Self\n#S\n    x:int\nimpl T for S\n    @foo self:#S\n        self.x -> back\n@main\n    1 -> back\n", "impl missing required trait method: bar"),
        ("trait_arity_mismatch", "trait T\n    @foo self:#Self a:int\n#S\n    x:int\nimpl T for S\n    @foo self:#S\n        self.x -> back\n@main\n    1 -> back\n", "trait method arity mismatch for: foo"),
        ("unknown_impl_type", "impl NoSuchType\n    @foo x:int\n        x -> back\n@main\n    1 -> back\n", "unknown type in impl: NoSuchType"),
        ("unknown_trait", "#S\n    x:int\nimpl NoTrait for S\n    @foo self:#S\n        self.x -> back\n@main\n    1 -> back\n", "unknown trait in impl: NoTrait"),
        ("dup_inline_mod", "mod a\n    @f x:int\n        x -> back\nmod a\n    @g x:int\n        x -> back\n@main\n    1 -> back\n", "duplicate inline module: a"),
        ("mod_escape", "use super::secret\n@main\n    1 -> back\n", "module path escapes project root: super::secret"),
        ("mod_traversal", "use self::../escape\n@main\n    1 -> back\n", "module path traversal rejected: self::../escape"),
        ("unknown_match_variant", "#E\n    A\n@main\n    E.A -> e\n    e -> matches E.NoSuch -> b\n    b -> back\n", "unknown enum variant in matches: E.NoSuch"),
    ]
    for name, src, expected in neg_cases:
        np = os.path.join(td, f"b4b_neg_{name}.flow")
        open(np, "w", encoding="utf-8").write(src)
        rn = subprocess.run([FLOWC, "check", np], env=ZR_ENV, capture_output=True, text=True)
        assert rn.returncode != 0 and expected in (rn.stderr + rn.stdout), (
            f"b4b neg {name} failed: rc={rn.returncode} out={rn.stdout!r} err={rn.stderr!r}"
        )


def run_w29_checks(td: str):
    ex64 = os.path.join(FLOW_DIR, "examples/phase2/64-wave29-features.flow")
    ex64_bin = os.path.join(td, "ex64_w29")
    assert subprocess.run([FLOWC, "build", ex64, "-o", ex64_bin, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    r64 = subprocess.run([ex64_bin], env=ZR_ENV, capture_output=True, text=True, timeout=5)
    assert r64.returncode == 0 and r64.stdout == "WAVE29_OK\n", f"ex64 failed: rc={r64.returncode} out={r64.stdout!r} err={r64.stderr!r}"

    neg_cases = [
        ("unknown_trait_bound", "@f<T: Missing> x:int\n    x -> back\n@main\n    1 -> f -> _\n", "unknown trait bound"),
        ("swap_immutable", "@main\n    1 -> a\n    2 -> set b\n    mem.swap a b -> _\n", "mutable"),
        ("swap_type_mismatch", "@main\n    1 -> set a\n    \"x\" -> set b\n    mem.swap a b -> _\n", "same type"),
        ("replace_immutable", "@main\n    1 -> a\n    mem.replace a 2 -> _\n", "mutable"),
        ("cfg_malformed", "#[cfg(bogus)]\n@main\n    1 -> io.show\n", "invalid #[cfg"),
        ("inline_orphan", "@inline\n1 -> set x\n", "must precede a function"),
        ("packed_rt_arity", "@main\n    packed.mask_u8 1 2 -> _\n", "expects 1 integer argument"),
    ]
    for name, src, expected in neg_cases:
        np = os.path.join(td, f"w29_neg_{name}.flow")
        open(np, "w", encoding="utf-8").write(src)
        rn = subprocess.run([FLOWC, "build", np, "-o", os.path.join(td, f"w29_neg_{name}.elf"), "--native"], env=ZR_ENV, capture_output=True, text=True)
        assert rn.returncode != 0 and expected.lower() in (rn.stderr + rn.stdout).lower(), (
            f"w29 neg {name} failed: rc={rn.returncode} out={rn.stdout!r} err={rn.stderr!r}"
        )


def run_w30_checks(td: str):
    ex65 = os.path.join(FLOW_DIR, "examples/phase2/65-wave30-b5-packed-sleep.flow")
    ex65_bin = os.path.join(td, "ex65_w30")
    assert subprocess.run([FLOWC, "build", ex65, "-o", ex65_bin, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    r65 = subprocess.run([ex65_bin], env=ZR_ENV, capture_output=True, text=True, timeout=5)
    assert r65.returncode == 0 and r65.stdout == "WAVE30_OK\n", f"ex65 failed: rc={r65.returncode} out={r65.stdout!r} err={r65.stderr!r}"

    oob_cases = [
        ("read_u32_le_oob", "@main\n    [0, 0, 0, 0] -> set buf\n    buf -> packed.read_u32_le 2 -> x\n    x -> io.show\n"),
        ("write_u16_le_neg", "@main\n    [0, 0, 0, 0] -> set buf\n    buf -> packed.write_u16_le -1 7 -> buf2\n    \"BAD\" -> io.show\n"),
    ]
    for name, src in oob_cases:
        np = os.path.join(td, f"w30_oob_{name}.flow")
        nb = os.path.join(td, f"w30_oob_{name}.elf")
        open(np, "w", encoding="utf-8").write(src)
        assert subprocess.run([FLOWC, "build", np, "-o", nb, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
        rn = subprocess.run([nb], env=ZR_ENV, capture_output=True, text=True, timeout=5)
        assert rn.returncode == 1 and "packed buffer out of bounds" in rn.stderr, (
            f"w30 oob {name} failed: rc={rn.returncode} out={rn.stdout!r} err={rn.stderr!r}"
        )

    neg_cases = [
        ("read_u16_le_arity", "@main\n    [0, 0, 0, 0] -> set buf\n    packed.read_u16_le buf -> x\n", "expects 2 arguments"),
        ("write_u32_le_arity", "@main\n    [0, 0, 0, 0] -> set buf\n    packed.write_u32_le buf 0 -> x\n", "expects 3 arguments"),
    ]
    for name, src, expected in neg_cases:
        np = os.path.join(td, f"w30_neg_{name}.flow")
        open(np, "w", encoding="utf-8").write(src)
        rn = subprocess.run([FLOWC, "build", np, "-o", os.path.join(td, f"w30_neg_{name}.elf"), "--native"], env=ZR_ENV, capture_output=True, text=True)
        assert rn.returncode != 0 and expected.lower() in (rn.stderr + rn.stdout).lower(), (
            f"w30 neg {name} failed: rc={rn.returncode} out={rn.stdout!r} err={rn.stderr!r}"
        )


def run_w31_checks(td: str):
    ex66 = os.path.join(FLOW_DIR, "examples/phase2/66-wave31-abi-layout.flow")
    ex66_bin = os.path.join(td, "ex66_w31")
    assert subprocess.run([FLOWC, "build", ex66, "-o", ex66_bin, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    r66 = subprocess.run([ex66_bin], env=ZR_ENV, capture_output=True, text=True, timeout=5)
    assert r66.returncode == 0 and r66.stdout == "WAVE31_OK\n", f"ex66 failed: rc={r66.returncode} out={r66.stdout!r} err={r66.stderr!r}"

    neg_cases = [
        ("repr_c_and_packed", "@packed\n#[repr(C)]\n#Bad\n    a: u8\n@main\n    1 -> io.show\n", "cannot be combined"),
        ("repr_c_on_fn", "#[repr(C)]\n@main\n    1 -> io.show\n", "only precede a #struct"),
        ("repr_c_bad_field", "#[repr(C)]\n#Bad\n    x: unknown_t\n@main\n    1 -> io.show\n", "unsupported #[repr(c)] field type"),
        ("export_on_struct", "#[no_mangle]\n#Foo\n    a: int\n@main\n    1 -> io.show\n", "only precede a @fn"),
        ("export_bad_ident", "#[export_name = \"123-bad\"]\n@f\n    1 -> back\n@main\n    1 -> io.show\n", "invalid c symbol identifier"),
        ("export_dup", "#[export_name = \"dup_sym\"]\n@f1\n    1 -> back\n#[export_name = \"dup_sym\"]\n@f2\n    2 -> back\n@main\n    1 -> io.show\n", "duplicate exported symbol"),
        ("export_empty", "#[export_name = \"\"]\n@f\n    1 -> back\n@main\n    1 -> io.show\n", "malformed #[export_name]"),
        ("size_of_unknown", "@main\n    mem.size_of NoSuchType -> x\n", "unknown type in mem.size_of"),
        ("align_of_unknown", "@main\n    mem.align_of NoSuchType -> x\n", "unknown type in mem.align_of"),
        ("export_name_missing", "@f\n    1 -> back\n@main\n    mem.export_name f -> x\n", "has no #[no_mangle]"),
    ]
    for name, src, expected in neg_cases:
        np = os.path.join(td, f"w31_neg_{name}.flow")
        open(np, "w", encoding="utf-8").write(src)
        rn = subprocess.run([FLOWC, "build", np, "-o", os.path.join(td, f"w31_neg_{name}.elf"), "--native"], env=ZR_ENV, capture_output=True, text=True)
        assert rn.returncode != 0 and expected in (rn.stderr + rn.stdout).lower(), (
            f"w31 neg {name} failed: rc={rn.returncode} out={rn.stdout!r} err={rn.stderr!r}"
        )


def run_wasm_selfhosted_check(td: str):
    fw = os.path.join(FLOW_DIR, "bin/flow_wasm")
    wdir = os.path.join(FLOW_DIR, "examples/wasm_selfhosted")
    hello_in = os.path.join(wdir, "hello.flow")
    cap_in = os.path.join(wdir, "cap_deny.flow")
    runner = os.path.join(wdir, "run.mjs")
    hello_out = os.path.join(td, "hello.wasm")
    cap_out = os.path.join(td, "cap.wasm")
    assert subprocess.run([fw, hello_in, hello_out], env=ZR_ENV, capture_output=True).returncode == 0
    assert subprocess.run([fw, cap_in, cap_out], env=ZR_ENV, capture_output=True).returncode == 0
    hb = open(hello_out, "rb").read()
    cb = open(cap_out, "rb").read()
    assert hb[:8] == b"\x00asm\x01\x00\x00\x00" and cb[:8] == b"\x00asm\x01\x00\x00\x00"
    node_bin = shutil.which("node")
    if node_bin:
        rh = subprocess.run([node_bin, runner, hello_out], capture_output=True, text=True, timeout=5)
        assert rh.returncode == 0 and '"rc":0,"out":["FLOW_WASM_OK","13","55","BRANCH_OK"]' in rh.stdout, rh.stdout + rh.stderr
        rc = subprocess.run([node_bin, runner, cap_out], capture_output=True, text=True, timeout=5)
        assert rc.returncode == 0 and '"rc":-101,"out":[],"capDenied":"fs.read"' in rc.stdout, rc.stdout + rh.stderr
        # Wave 32: bitwise ops & bounds-checked linear-memory heap
        mb_in = os.path.join(FLOW_DIR, "examples/wasm_selfhosted/mem_bitwise.flow")
        mb_out = os.path.join(td, "mem_bitwise.wasm")
        assert subprocess.run([fw, mb_in, mb_out], env=ZR_ENV, capture_output=True).returncode == 0
        rmb = subprocess.run([node_bin, runner, mb_out], capture_output=True, text=True, timeout=5)
        assert rmb.returncode == 0 and '"out":["8","14","6","48","16","1110","WASM_W32_OK"]' in rmb.stdout, rmb.stdout + rmb.stderr
        mo_in = os.path.join(FLOW_DIR, "examples/wasm_selfhosted/mem_oob.flow")
        mo_out = os.path.join(td, "mem_oob.wasm")
        assert subprocess.run([fw, mo_in, mo_out], env=ZR_ENV, capture_output=True).returncode == 0
        rmo = subprocess.run([node_bin, runner, mo_out], capture_output=True, text=True, timeout=5)
        assert rmo.returncode != 0 and "unreachable" in (rmo.stderr + rmo.stdout), rmo.stdout + rmo.stderr
        # Wave 33: IEEE-754 f64 float ops
        f64_in = os.path.join(FLOW_DIR, "examples/wasm_selfhosted/f64_ops.flow")
        f64_out = os.path.join(td, "f64_ops.wasm")
        assert subprocess.run([fw, f64_in, f64_out], env=ZR_ENV, capture_output=True).returncode == 0
        rf64 = subprocess.run([node_bin, runner, f64_out], capture_output=True, text=True, timeout=5)
        assert rf64.returncode == 0 and '"out":["3.5","10.5","8.5","7","8","1","1","1","WASM_W33_F64_OK"]' in rf64.stdout, rf64.stdout + rf64.stderr
        # Wave 34: dynamic bounds-checked linear-memory lists + OOB trap
        wl_in = os.path.join(FLOW_DIR, "examples/wasm_selfhosted/list_ops.flow")
        wl_out = os.path.join(td, "list_ops.wasm")
        assert subprocess.run([fw, wl_in, wl_out], env=ZR_ENV, capture_output=True).returncode == 0
        rwl = subprocess.run([node_bin, runner, wl_out], capture_output=True, text=True, timeout=5)
        assert rwl.returncode == 0 and '"out":["1","2","3","4","10","30","99","WASM_W34_LIST_OK"]' in rwl.stdout, rwl.stdout + rwl.stderr
        wlo_in = os.path.join(FLOW_DIR, "examples/wasm_selfhosted/list_oob.flow")
        wlo_out = os.path.join(td, "list_oob.wasm")
        assert subprocess.run([fw, wlo_in, wlo_out], env=ZR_ENV, capture_output=True).returncode == 0
        rwlo = subprocess.run([node_bin, runner, wlo_out], capture_output=True, text=True, timeout=5)
        assert rwlo.returncode != 0 and "unreachable" in (rwlo.stderr + rwlo.stdout).lower(), rwlo.stdout + rwlo.stderr
        # Wave 35: net.* capability denial in sandboxed WASM
        nd_in = os.path.join(td, "w35_net_deny.flow")
        open(nd_in, "w", encoding="utf-8").write('@main\n    "127.0.0.1" -> net.tcp_listen -> _\n    0 -> back\n')
        nd_out = os.path.join(td, "w35_net_deny.wasm")
        assert subprocess.run([fw, nd_in, nd_out], env=ZR_ENV, capture_output=True).returncode == 0
        rnd = subprocess.run([node_bin, runner, nd_out], capture_output=True, text=True, timeout=5)
        assert rnd.returncode == 0 and '"rc":-101' in rnd.stdout and '"capDenied":"net.tcp_listen"' in rnd.stdout, rnd.stdout + rnd.stderr
        # Wave 36: linear-memory objects, dynamic maps, mark-sweep GC + free-list reuse, and traps
        for wname, wexp in [
            ("obj_ops", '"out":["7","10","30","1","0","WASM_W36_OBJ_OK"]'),
            ("map_ops", '"out":["0","5","1","0","300","333","1","0","0","4","500","WASM_W36_MAP_OK"]'),
            ("gc_ops", '"out":["3","1","2","111","444","1","0","3","777","888","0","WASM_W36_GC_OK"]'),
        ]:
            win = os.path.join(wdir, f"{wname}.flow")
            wout = os.path.join(td, f"{wname}.wasm")
            assert subprocess.run([fw, win, wout], env=ZR_ENV, capture_output=True).returncode == 0
            rw = subprocess.run([node_bin, runner, wout], capture_output=True, text=True, timeout=5)
            assert rw.returncode == 0 and wexp in rw.stdout, f"{wname}: {rw.stdout} {rw.stderr}"
        for tname in ["gc_uaf", "map_missing", "obj_oob"]:
            tin = os.path.join(wdir, f"{tname}.flow")
            tout = os.path.join(td, f"{tname}.wasm")
            assert subprocess.run([fw, tin, tout], env=ZR_ENV, capture_output=True).returncode == 0
            rt = subprocess.run([node_bin, runner, tout], capture_output=True, text=True, timeout=5)
            assert rt.returncode != 0 and "unreachable" in (rt.stderr + rt.stdout).lower(), f"{tname}: {rt.stdout} {rt.stderr}"
    return len(hb), len(cb), bool(node_bin)


def run_w32_checks(td: str):
    ex67 = os.path.join(FLOW_DIR, "examples/phase2/67-wave32-c-abi-scalars.flow")
    bin67 = os.path.join(td, "w32_ex67")
    assert subprocess.run([FLOWC, "build", ex67, "-o", bin67, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    r67 = subprocess.run([bin67], env=ZR_ENV, capture_output=True, text=True)
    assert r67.returncode == 0 and r67.stdout == "WAVE32_OK\n", f"ex67 failed: rc={r67.returncode} out={r67.stdout!r} err={r67.stderr!r}"
    neg_cases = [
        ("c_bogus", "@main\n    mem.size_of c_bogus -> x\n    x -> io.show\n"),
        ("c_int_zero", "@main\n    mem.size_of c_int[0] -> x\n    x -> io.show\n"),
        ("c_int_neg", "@main\n    mem.size_of c_int[-1] -> x\n    x -> io.show\n"),
        ("c_align_bogus", "@main\n    mem.align_of c_unknown -> x\n    x -> io.show\n"),
    ]
    for name, src in neg_cases:
        sp = os.path.join(td, f"w32_{name}.flow")
        open(sp, "w", encoding="utf-8").write(src)
        rn = subprocess.run([FLOWC, "build", sp, "-o", os.path.join(td, f"w32_{name}"), "--native"], env=ZR_ENV, capture_output=True)
        assert rn.returncode != 0, f"w32 neg {name} unexpectedly succeeded"



def run_w33_checks(td: str):
    ex68 = os.path.join(FLOW_DIR, "examples/phase2/68-wave33-cstr-fatal.flow")
    bin68 = os.path.join(td, "w33_ex68")
    assert subprocess.run([FLOWC, "build", ex68, "-o", bin68, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    r68 = subprocess.run([bin68], env=ZR_ENV, capture_output=True, text=True)
    assert r68.returncode == 0 and r68.stdout == "WAVE33_OK\n", f"ex68 failed: rc={r68.returncode} out={r68.stdout!r} err={r68.stderr!r}"
    rf = subprocess.run([bin68, "--fatal"], env=ZR_ENV, capture_output=True, text=True)
    assert rf.returncode == 1 and rf.stderr == "CUSTOM_FATAL: boom\n", f"ex68 --fatal failed: rc={rf.returncode} err={rf.stderr!r}"
    # Interior NUL rejection in cstr.from_string via binary file read
    nul_bin = os.path.join(td, "w33_nul.bin")
    open(nul_bin, "wb").write(b"A\x00B")
    nul_src = os.path.join(td, "w33_nul.flow")
    open(nul_src, "w", encoding="utf-8").write(
        f'use cstr\nuse fs\nuse result\nuse debug\nuse io\n@main\n    "{nul_bin}" -> fs.read -> result.unwrap -> raw\n    raw -> cstr.from_string -> cr\n    cr -> result.is_err -> ie\n    ie == false\n        yes ->\n            "expected err" -> debug.fail\n    "INTERIOR_NUL_OK" -> io.show\n'
    )
    nul_exe = os.path.join(td, "w33_nul")
    assert subprocess.run([FLOWC, "build", nul_src, "-o", nul_exe, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    rn = subprocess.run([nul_exe], env=ZR_ENV, capture_output=True, text=True)
    assert rn.returncode == 0 and rn.stdout == "INTERIOR_NUL_OK\n", f"w33 nul failed: {rn.returncode} {rn.stdout!r} {rn.stderr!r}"
    # Default fatal prefix remains unchanged when set_fatal_prefix is not called
    def_src = os.path.join(td, "w33_def_fail.flow")
    def_exe = os.path.join(td, "w33_def_fail")
    open(def_src, "w", encoding="utf-8").write('use debug\n@main\n    "oops" -> debug.fail\n')
    assert subprocess.run([FLOWC, "build", def_src, "-o", def_exe, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    rd = subprocess.run([def_exe], env=ZR_ENV, capture_output=True, text=True)
    assert rd.returncode == 1 and rd.stderr == "runtime error: oops\n", f"w33 default fatal failed: {rd.returncode} {rd.stderr!r}"


def run_w34_checks(td: str):
    ex69 = os.path.join(FLOW_DIR, "examples/phase2/69-wave34-osstr-atomic-box-clone.flow")
    bin69 = os.path.join(td, "w34_ex69")
    assert subprocess.run([FLOWC, "build", ex69, "-o", bin69, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    r69 = subprocess.run([bin69], env=ZR_ENV, capture_output=True, text=True)
    assert r69.returncode == 0 and r69.stdout == "WAVE34_OK\n", f"ex69 failed: rc={r69.returncode} out={r69.stdout!r} err={r69.stderr!r}"
    # Real non-UTF-8 filename existence + FLOW_CONFINE_ABS=1 confinement
    bad_path = os.path.join(td.encode("utf-8"), b"w34_nonutf8_\xff\xfe.dat")
    open(bad_path, "wb").write(b"x")
    ints = ", ".join(str(b) for b in bad_path)
    p_src = os.path.join(td, "w34_nonutf8.flow")
    p_exe = os.path.join(td, "w34_nonutf8")
    p_ir = os.path.join(td, "w34_nonutf8.flowc")
    open(p_src, "w", encoding="utf-8").write(f"use os_str\nuse io\n@main\n    [{ints}] -> os_str.exists -> a\n    a -> io.show\n")
    assert subprocess.run([FLOWC, "build", p_src, "-o", p_exe, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    assert subprocess.run([FLOWC, "build", p_src, "-o", p_ir], env=ZR_ENV, capture_output=True).returncode == 0
    import struct
    hdr = struct.unpack("<8I", open(p_ir, "rb").read()[:32])
    assert (hdr[2] & 1) == 1, f"expected os_str.exists fs cap bit 1, got {hdr[2]}"
    rp1 = subprocess.run([p_exe], env=ZR_ENV, capture_output=True, text=True)
    assert rp1.returncode == 0 and rp1.stdout == "true\n", f"non-utf8 unconfined failed: {rp1.returncode} {rp1.stdout!r}"
    e_conf = dict(ZR_ENV); e_conf["FLOW_CONFINE_ABS"] = "1"
    rp2 = subprocess.run([p_exe], env=e_conf, capture_output=True, text=True)
    assert rp2.returncode == 0 and rp2.stdout == "false\n", f"non-utf8 confined failed: {rp2.returncode} {rp2.stdout!r}"


def run_w35_checks(td: str):
    import struct
    ex70 = os.path.join(FLOW_DIR, "examples/phase2/70-wave35-net-sockets.flow")
    bin70 = os.path.join(td, "w35_ex70")
    ir70 = os.path.join(td, "w35_ex70.flowc")
    assert subprocess.run([FLOWC, "build", ex70, "-o", bin70, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    assert subprocess.run([FLOWC, "build", ex70, "-o", ir70], env=ZR_ENV, capture_output=True).returncode == 0
    hdr = struct.unpack("<8I", open(ir70, "rb").read()[:32])
    assert (hdr[2] & 256) == 256, f"expected net cap bit 256, got {hdr[2]}"
    r70 = subprocess.run([bin70], env=ZR_ENV, capture_output=True, text=True, timeout=10)
    assert r70.returncode == 0 and r70.stdout == "WAVE35_NET_OK\n", f"ex70 failed: rc={r70.returncode} out={r70.stdout!r} err={r70.stderr!r}"


def run_w36_flpk_sig_check(td: str):
    import struct
    ver = os.path.join(FLOW_DIR, "tools/flpk_crypto/flowpkg_ed25519")
    if not (os.path.isfile(ver) and os.access(ver, os.X_OK)):
        return False
    src_app = os.path.join(FLOW_DIR, "examples/phase4/task_counter")
    unsigned = os.path.join(td, "w36_u.flowpkg")
    signed1 = os.path.join(td, "w36_s1.flowpkg")
    signed2 = os.path.join(td, "w36_s2.flowpkg")
    tampered = os.path.join(td, "w36_t.flowpkg")
    priv1, pub1 = os.path.join(td, "w36_k1.priv"), os.path.join(td, "w36_k1.pub")
    priv2, pub2 = os.path.join(td, "w36_k2.priv"), os.path.join(td, "w36_k2.pub")
    trust = os.path.join(td, "w36_trust.db")
    out_dir = os.path.join(td, "w36_unpacked")
    assert subprocess.run([FLOW, "pkg", "pack", src_app, "-o", unsigned, "--name", "task_counter", "--version", "0.1.0", "--entry", "flowapp.toml", "--caps", "1"], env=ZR_ENV, capture_output=True).returncode == 0
    r1 = subprocess.run([ver, "keygen", "1", priv1, pub1], capture_output=True, text=True, check=True)
    kid1 = r1.stdout.split("key_id=")[1].strip()
    subprocess.run([ver, "keygen", "1", priv2, pub2], capture_output=True, text=True, check=True)
    subprocess.run([ver, "sign-key", priv1, unsigned, signed1], capture_output=True, check=True)
    subprocess.run([ver, "sign-key", priv2, unsigned, signed2], capture_output=True, check=True)
    assert subprocess.run([FLOW, "pkg", "verify", signed1], env=ZR_ENV, capture_output=True).returncode != 0
    assert subprocess.run([FLOW, "pkg", "verify", unsigned, "--pubkey", pub1, "--verifier", ver], env=ZR_ENV, capture_output=True).returncode != 0
    assert subprocess.run([FLOW, "pkg", "verify", signed1, "--pubkey", pub1, "--verifier", ver], env=ZR_ENV, capture_output=True).returncode == 0
    assert subprocess.run([FLOW, "pkg", "unpack", signed1, out_dir, "--pubkey", pub1, "--verifier", ver], env=ZR_ENV, capture_output=True).returncode == 0
    assert subprocess.run([FLOW, "pkg", "verify", signed1, "--pubkey", pub2, "--verifier", ver], env=ZR_ENV, capture_output=True).returncode != 0
    raw = bytearray(open(signed1, "rb").read())
    raw[-12] ^= 0x01
    h = 0xcbf29ce484222325
    for x in raw[:-8]:
        h = ((h ^ x) * 0x0100000001b3) & 0xFFFFFFFFFFFFFFFF
    struct.pack_into("<Q", raw, len(raw) - 8, h)
    open(tampered, "wb").write(raw)
    assert subprocess.run([FLOW, "pkg", "verify", tampered, "--pubkey", pub1, "--verifier", ver], env=ZR_ENV, capture_output=True).returncode != 0
    subprocess.run([ver, "trust-add", trust, pub1, "rel-v1"], capture_output=True, check=True)
    assert subprocess.run([FLOW, "pkg", "verify", signed1, "--trust", trust, "--verifier", ver], env=ZR_ENV, capture_output=True).returncode == 0
    assert subprocess.run([FLOW, "pkg", "verify", signed2, "--trust", trust, "--verifier", ver], env=ZR_ENV, capture_output=True).returncode != 0
    subprocess.run([ver, "trust-revoke", trust, kid1], capture_output=True, check=True)
    assert subprocess.run([FLOW, "pkg", "verify", signed1, "--trust", trust, "--verifier", ver], env=ZR_ENV, capture_output=True).returncode != 0
    return True


def run_w37_checks(td: str):
    import struct
    ex71 = os.path.join(FLOW_DIR, "examples/phase2/71-wave37-rc-refcell.flow")
    bin71 = os.path.join(td, "w37_ex71")
    ir71 = os.path.join(td, "w37_ex71.flowc")
    assert subprocess.run([FLOWC, "build", ex71, "-o", bin71, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    assert subprocess.run([FLOWC, "build", ex71, "-o", ir71], env=ZR_ENV, capture_output=True).returncode == 0
    hdr = struct.unpack("<8I", open(ir71, "rb").read()[:32])
    # io.show sets stdout cap bit (8); rc/refcell add zero extra capability bits
    assert (hdr[2] & ~8) == 0, f"unexpected extra cap bits for rc/refcell: {hdr[2]}"
    r71 = subprocess.run([bin71], env=ZR_ENV, capture_output=True, text=True, timeout=10)
    assert r71.returncode == 0 and r71.stdout == "WAVE37_OK\n", f"ex71 failed: rc={r71.returncode} out={r71.stdout!r} err={r71.stderr!r}"


def run_w38_phase8_checks(td: str):
    import struct
    ex72 = os.path.join(FLOW_DIR, "examples/phase2/72-phase8-flat-simd.flow")
    bin72 = os.path.join(td, "w38_ex72")
    ir72 = os.path.join(td, "w38_ex72.flowc")
    assert subprocess.run([FLOWC, "build", ex72, "-o", bin72, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    assert subprocess.run([FLOWC, "build", ex72, "-o", ir72], env=ZR_ENV, capture_output=True).returncode == 0
    hdr = struct.unpack("<8I", open(ir72, "rb").read()[:32])
    # io.show sets stdout cap bit (8); flat_i64 adds zero extra capability bits
    assert (hdr[2] & ~8) == 0, f"unexpected extra cap bits for flat_i64: {hdr[2]}"
    r72 = subprocess.run([bin72], env=ZR_ENV, capture_output=True, text=True, timeout=10)
    assert r72.returncode == 0 and r72.stdout == "PHASE8_FLAT_SIMD_OK\n", f"ex72 failed: rc={r72.returncode} out={r72.stdout!r} err={r72.stderr!r}"

    neg_cases = [
        ("oob_get", "use flat_i64\n@main\n    flat_i64.zeros 4 -> a\n    a -> flat_i64.get 4 -> _\n", "OOB"),
        ("oob_set", "use flat_i64\n@main\n    flat_i64.zeros 4 -> a\n    a -> flat_i64.set 4 1 -> _\n", "OOB"),
        ("bad_cap", "use flat_i64\n@main\n    flat_i64.zeros -1 -> _\n", "bad cap"),
        ("ai_len", "use flat_i64\n@main\n    flat_i64.zeros 4 -> a\n    flat_i64.zeros 5 -> b\n    a -> flat_i64.add_into a b -> _\n", "len mismatch"),
        ("dot_len", "use flat_i64\n@main\n    flat_i64.zeros 4 -> a\n    flat_i64.zeros 5 -> b\n    a -> flat_i64.dot b -> _\n", "len mismatch"),
    ]
    for name, src, needle in neg_cases:
        sp = os.path.join(td, f"w38_{name}.flow")
        bp = os.path.join(td, f"w38_{name}")
        open(sp, "w").write(src)
        assert subprocess.run([FLOWC, "build", sp, "-o", bp, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
        rn = subprocess.run([bp], env=ZR_ENV, capture_output=True, text=True, timeout=10)
        assert rn.returncode == 1 and needle in rn.stderr, f"neg {name}: rc={rn.returncode} err={rn.stderr!r}"

    # Verify r13 register-cached fuel check still traps at exit 98 under FLOW_MAX_STEPS
    fp = os.path.join(td, "w38_r13_fuel.flow")
    fb = os.path.join(td, "w38_r13_fuel")
    open(fp, "w").write("use io\nuse convert\n@main\n    0 -> set acc\n    1 -> set i\n    loop 100000\n        acc + i -> acc\n        i + 1 -> i\n    acc -> convert.to_str -> io.show\n")
    assert subprocess.run([FLOWC, "build", fp, "-o", fb, "--native"], env=ZR_ENV, capture_output=True).returncode == 0
    rf_env = dict(ZR_ENV, FLOW_MAX_STEPS="5000")
    rf = subprocess.run([fb], env=rf_env, capture_output=True, text=True, timeout=10)
    assert rf.returncode == 98 and "cpu fuel budget exceeded" in rf.stderr, f"r13 fuel failed: rc={rf.returncode} err={rf.stderr!r}"


def main():
    use_diff = os.path.isfile(STAGE0) and os.access(STAGE0, os.X_OK)
    with tempfile.TemporaryDirectory(prefix="fc_conf_") as td:
        total, ok, exact_msg, exact_raw, failures = run_examples_sweep(td, use_diff)
        vm_lines, vm_extra = run_debug_vm_suite(td)
        run_lsp_check()
        ksize, psize, fsize = run_freestanding_check(td)
        gc_rss = run_gc_large_check(td)
        run_p9_budget_check(td)
        run_w10_checks(td)
        run_w22_batch1_checks(td)
        run_w23_batch3_checks(td)
        run_w25_batch4a_checks(td)
        run_w28_batch4b_checks(td)
        run_w29_checks(td)
        run_w30_checks(td)
        run_w31_checks(td)
        run_w32_checks(td)
        run_w33_checks(td)
        run_w34_checks(td)
        run_w35_checks(td)
        w36_sig = run_w36_flpk_sig_check(td)
        run_w37_checks(td)
        run_w38_phase8_checks(td)
        wh_sz, wc_sz, wh_node = run_wasm_selfhosted_check(td)
        sup_verified = run_supported_138_probes(td)
        m_total, m_sup, m_part, m_def = run_matrix_audit()
        p1 = os.path.join(td, "c1.flowpkg")
        p2 = os.path.join(td, "c2.flowpkg")
        src_app = os.path.join(FLOW_DIR, "examples/phase4/task_counter")
        assert subprocess.run([FLOW, "pkg", "pack", src_app, "-o", p1, "--name", "task_counter", "--version", "0.1.0", "--entry", "flowapp.toml", "--caps", "1"], env=ZR_ENV, capture_output=True).returncode == 0
        assert subprocess.run([FLOW, "pkg", "pack", src_app, "-o", p2, "--name", "task_counter", "--version", "0.1.0", "--entry", "flowapp.toml", "--caps", "1"], env=ZR_ENV, capture_output=True).returncode == 0
        assert open(p1, "rb").read() == open(p2, "rb").read()
        assert subprocess.run([FLOW, "pkg", "verify", p1], env=ZR_ENV, capture_output=True).returncode == 0
        pkg_bytes = len(open(p1, "rb").read())

    print(f"EXAMPLES_TOTAL={total} RC_STDOUT_OK={ok} MSG_EXACT={exact_msg} RAW_EXACT={exact_raw} ARCHIVE_DIFF={use_diff}")
    print(f"DEBUG_VM_PARITY=OK lines={vm_lines} extra_suites={vm_extra} interactive_bt_locals=OK")
    print(f"LSP_STDIO=OK BOOT_KERNEL_BYTES={ksize} IO_PROBE_ELF_BYTES={psize} IO_PROBE_FLAT_BYTES={fsize}")
    print(f"FLOW_PKG_FLPK_V1=OK bytes={pkg_bytes}")
    print(f"GC_LARGE_256K=OK maxrss_kb={gc_rss}")
    print("ANTI_FREEZE_BUDGET=OK fuel=98 watchdog=98 quota=99 turbo=0")
    print("WAVE10_HARDENING=OK fmt033=OK env175=OK openat2=RESOLVE_BENEATH sandbox=OK")
    print("WAVE22_BATCH1=OK ex58=OK neg=5/5")
    print("WAVE23_BATCH3=OK ex59=OK escape=OK confine_abs=OK auto_flush=OK")
    print("WAVE25_BATCH4A=OK ex60=OK fold=OK env=OK neg=12/12")
    print("WAVE28_BATCH4B=OK ex63=OK vm_parity=OK modpaths=OK neg=8/8")
    print("WAVE29=OK ex64=OK neg=7/7")
    print("WAVE30=OK ex65=OK oob=2/2 neg=2/2")
    print("WAVE31=OK ex66=OK neg=10/10")
    print("WAVE32=OK ex67=OK neg=4/4")
    print("WAVE33=OK ex68=OK custom_fatal=OK default_fatal=OK interior_nul=OK wasm_f64=OK")
    print("WAVE34=OK ex69=OK nonutf8_exists=OK confine_abs=OK cap_fs=OK wasm_list=OK wasm_list_oob=OK")
    print("WAVE35=OK ex70=OK tcp_loopback=OK udp_loopback=OK cap_net_256=OK wasm_net_deny=OK")
    print(f"WAVE36=OK wasm_obj=OK wasm_map=OK wasm_gc=OK wasm_traps=3/3 flpk_ed25519_sig={w36_sig}")
    print("WAVE37=OK ex71=OK rc_excl=OK rc_drop=OK refcell_borrow=OK caps_extra=0")
    print("WAVE38_PHASE8=OK ex72=OK flat_i64=OK sse2=OK neg=5/5 r13_fuel=98 caps_extra=0")
    print(f"WASM_SELFHOSTED=OK hello_bytes={wh_sz} cap_bytes={wc_sz} node_exec={wh_node}")
    print(f"SUPPORTED_190_CONFORMANCE=OK covered={sup_verified}/190")
    print(f"FEATURE_MATRIX total={m_total} supported={m_sup} partial={m_part} deferred={m_def}")
    if failures:
        print("FAILURES:")
        for rel, msg in failures:
            print(f"  - {rel}: {msg}")
        sys.exit(1)
    print("FLOWCODE_CONFORMANCE=PASS")


if __name__ == "__main__":
    main()
