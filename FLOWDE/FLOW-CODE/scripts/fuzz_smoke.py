#!/usr/bin/env python3
"""Corpus-seeded fuzzing smoke harness for FlowCode toolchain (Phase 5 Step 5.3).

Exercises 4 security-critical parsing boundaries with deterministic mutations:
  1. `flowc check` (lexer, parser, module loader, type checker)
  2. `flow debug info` (`.flowc` FLWC v1/v2 binary loader)
  3. `flow pkg verify` (`FLPK` v1 binary unpacker + path-traversal & checksum guards)
  4. `flow freestanding` (`@no_std` validator & kernel emitter)

Any signal crash (rc < 0, e.g. SIGSEGV/SIGABRT) or timeout hang fails the run.
"""
import os
import random
import struct
import subprocess
import sys
import tempfile

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
FLOW = os.path.join(ROOT, "FLOW-CODE", "bin", "flow")
FLOWC = os.path.join(ROOT, "FLOW-CODE", "bin", "flowc")
ENV = {"PATH": "/usr/bin:/bin"}


def mutate_bytes(rng: random.Random, seed: bytes) -> bytes:
    buf = bytearray(seed)
    ops = rng.randint(1, 4)
    for _ in range(ops):
        kind = rng.randint(0, 4)
        if kind == 0 and buf:
            idx = rng.randrange(len(buf))
            buf[idx] ^= 1 << rng.randrange(8)
        elif kind == 1 and buf:
            cut = rng.randrange(len(buf))
            buf = buf[:cut]
        elif kind == 2:
            pos = rng.randrange(len(buf) + 1)
            buf[pos:pos] = bytes(rng.randrange(256) for _ in range(rng.randint(1, 12)))
        elif kind == 3 and buf:
            idx = rng.randrange(len(buf))
            buf[idx] = rng.choice([0, 0xFF, 0x7F, 0x80, ord("\n"), ord('"'), ord("/")])
        elif kind == 4 and len(buf) > 8:
            a = rng.randrange(len(buf) - 4)
            struct.pack_into("<I", buf, a, rng.choice([0, 1, 0xFFFFFFFF, 0x7FFFFFFF, 999999]))
    return bytes(buf)


def mutate_text(rng: random.Random, seed: str) -> str:
    tokens = [
        "use ", "fs", "sys", "@main", "@no_std", "@kernel", "loop ", "->", "=>",
        "match", "| ", "set ", "back", "stop", "next", "\"", "\n    ", "\n        ",
        "999999999999999999999999", "syscall", "../etc/passwd", "\x00", "🔥", "[]",
    ]
    out = seed
    for _ in range(rng.randint(1, 4)):
        if out and rng.random() < 0.4:
            a = rng.randrange(len(out))
            b = min(len(out), a + rng.randint(1, 16))
            out = out[:a] + rng.choice(tokens) + out[b:]
        else:
            out += rng.choice(tokens)
    return out


def check_proc(label: str, cmd: list[str], crashes: list[str]):
    try:
        r = subprocess.run(cmd, env=ENV, capture_output=True, timeout=3)
    except subprocess.TimeoutExpired:
        crashes.append(f"{label}: TIMEOUT")
        return
    if r.returncode < 0:
        crashes.append(f"{label}: SIGNAL rc={r.returncode} stderr={r.stderr[:120]!r}")


def main():
    rng = random.Random(20261221)
    crashes = []
    counts = {"parser": 0, "flowc_bin": 0, "flpk_bin": 0, "freestanding": 0}

    with tempfile.TemporaryDirectory(prefix="fc_fuzz_") as td:
        seed_src = os.path.join(ROOT, "FLOW-CODE", "examples", "phase1", "01-hello.flow")
        seed_bc = os.path.join(td, "seed.flowc")
        seed_pkg = os.path.join(td, "seed.flowpkg")
        seed_kern = os.path.join(ROOT, "FLOW-CODE", "examples", "kernel", "boot.flow")

        assert subprocess.run([FLOWC, "build", seed_src, "-o", seed_bc], env=ENV, capture_output=True).returncode == 0
        assert subprocess.run(
            [FLOW, "pkg", "pack", os.path.join(ROOT, "FLOW-CODE", "examples", "phase4", "task_counter"),
             "-o", seed_pkg, "--name", "fz", "--version", "0.1.0", "--caps", "1"],
            env=ENV, capture_output=True,
        ).returncode == 0

        src_text = open(seed_src, encoding="utf-8").read()
        bc_bytes = open(seed_bc, "rb").read()
        pkg_bytes = open(seed_pkg, "rb").read()
        kern_text = open(seed_kern, encoding="utf-8").read()

        # 1. Parser / checker fuzz (60 cases)
        for i in range(60):
            p = os.path.join(td, f"p{i}.flow")
            open(p, "w", encoding="utf-8", errors="ignore").write(mutate_text(rng, src_text))
            check_proc(f"parser[{i}]", [FLOWC, "check", p], crashes)
            counts["parser"] += 1

        # 2. FLWC bytecode loader fuzz (60 cases)
        for i in range(60):
            p = os.path.join(td, f"b{i}.flowc")
            open(p, "wb").write(mutate_bytes(rng, bc_bytes))
            check_proc(f"flowc_bin[{i}]", [FLOW, "debug", "info", p], crashes)
            counts["flowc_bin"] += 1

        # 3. FLPK package verifier fuzz (60 cases incl. explicit traversal injection)
        for i in range(60):
            p = os.path.join(td, f"k{i}.flowpkg")
            if i == 0:
                mut = pkg_bytes.replace(b"main.flow", b"../e.flow")
            else:
                mut = mutate_bytes(rng, pkg_bytes)
            open(p, "wb").write(mut)
            check_proc(f"flpk_bin[{i}]", [FLOW, "pkg", "verify", p], crashes)
            counts["flpk_bin"] += 1

        # 4. Freestanding @no_std validator fuzz (40 cases)
        for i in range(40):
            p = os.path.join(td, f"f{i}.flow")
            o = os.path.join(td, f"f{i}.elf")
            open(p, "w", encoding="utf-8", errors="ignore").write(mutate_text(rng, kern_text))
            check_proc(f"freestanding[{i}]", [FLOW, "freestanding", p, o], crashes)
            counts["freestanding"] += 1

    total = sum(counts.values())
    print(f"FUZZ_SMOKE total={total} counts={counts} crashes={len(crashes)}")
    if crashes:
        for c in crashes:
            print("  CRASH:", c)
        sys.exit(1)
    print("FUZZ_SMOKE=PASS")


if __name__ == "__main__":
    main()
