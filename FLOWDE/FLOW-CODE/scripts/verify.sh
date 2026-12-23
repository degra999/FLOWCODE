#!/bin/sh
set -eu

ROOT_DIR=$(pwd)
if [ ! -d "$ROOT_DIR/FLOW-CODE/bin" ] && [ -d "$ROOT_DIR/bin" ] && [ -d "$ROOT_DIR/compiler_fc" ]; then
  ROOT_DIR=$(dirname "$ROOT_DIR")
  cd "$ROOT_DIR"
fi
BIN_DIR="$ROOT_DIR/FLOW-CODE/bin"
TMP_DIR=$(mktemp -d /tmp/fc_verify_zr.XXXXXX)
trap 'rm -rf "$TMP_DIR"' EXIT

ZR_RUN() {
  env -i PATH=/usr/bin:/bin "$@"
}

echo "[1/12] Verifying SHA256SUMS for FLOW-CODE/bin/..."
sha256sum -c "$BIN_DIR/SHA256SUMS"

echo "[2/12] Checking W^X ELF64 headers (no RWE, no dynamic section)..."
for name in flow flowc flow_fmt flow_test flow_debug flow_lsp flow_pkg flow_freestanding flow_wasm; do
  bin="$BIN_DIR/$name"
  test -x "$bin" || { echo "FAIL: $bin not executable"; exit 1; }
  ph=$(readelf -lW "$bin")
  echo "$ph" | grep -q "RWE" && { echo "FAIL: $bin has RWE segment"; exit 1; }
  dyn=$(readelf -dW "$bin")
  echo "$dyn" | grep -q "There is no dynamic section" || { echo "FAIL: $bin is dynamically linked"; exit 1; }
done
echo "W^X + static ELF64 check OK (9/9)"

echo "[3/12] Verifying self-hosted fixed-point rebuild of flowc..."
ZR_RUN "$BIN_DIR/flowc" build FLOW-CODE/compiler_fc/flowc.flow -o "$TMP_DIR/flowc_rebuilt" --native
cmp "$BIN_DIR/flowc" "$TMP_DIR/flowc_rebuilt"
echo "Fixed-point rebuild OK (byte-identical to FLOW-CODE/bin/flowc)"

echo "[4/12] Verifying unified flow CLI subcommands..."
ver=$(ZR_RUN "$BIN_DIR/flow" version)
echo "$ver" | grep -q "self-hosted native x86-64"
out_hello=$(ZR_RUN "$BIN_DIR/flow" run FLOW-CODE/examples/phase1/01-hello.flow)
test "$out_hello" = "Halo FlowCode"
out_args=$(ZR_RUN "$BIN_DIR/flow" run FLOW-CODE/examples/phase2/25-cli-args.flow -- alpha --beta 42)
test "$out_args" = "[alpha, --beta, 42]"
ZR_RUN "$BIN_DIR/flow" check FLOW-CODE/examples/phase1/01-hello.flow >/dev/null
ZR_RUN "$BIN_DIR/flow" build FLOW-CODE/examples/phase1/01-hello.flow -o "$TMP_DIR/t01.flowc" >/dev/null
ZR_RUN "$BIN_DIR/flow" emit "$TMP_DIR/t01.flowc" "$TMP_DIR/t01.elf" >/dev/null
test "$(ZR_RUN "$TMP_DIR/t01.elf")" = "Halo FlowCode"
echo "flow CLI OK"

echo "[5/12] Verifying Phase 1 sweep (11 programs)..."
p1_pass=0
p1_total=0
for f in FLOW-CODE/examples/phase1/*.flow; do
  p1_total=$((p1_total + 1))
  base=$(basename "$f" .flow)
  ZR_RUN "$BIN_DIR/flowc" build "$f" -o "$TMP_DIR/p1_$base" --native >/dev/null
  ZR_RUN "$TMP_DIR/p1_$base" >"$TMP_DIR/p1_$base.out" 2>"$TMP_DIR/p1_$base.err"
  p1_pass=$((p1_pass + 1))
done
echo "Phase 1 compile+run OK ($p1_pass/$p1_total)"

echo "[6/12] Verifying Phase 2 compile+run sweep & 50-module-import-alias..."
p2_pass=0
p2_total=0
for f in FLOW-CODE/examples/phase2/*.flow; do
  p2_total=$((p2_total + 1))
  base=$(basename "$f" .flow)
  ZR_RUN "$BIN_DIR/flowc" build "$f" -o "$TMP_DIR/p2_$base" --native >/dev/null
  # Negative-exit programs (40..44) are expected to return non-zero
  if (cd "$(dirname "$f")" && ZR_RUN "$TMP_DIR/p2_$base" >"$TMP_DIR/p2_$base.out" 2>"$TMP_DIR/p2_$base.err"); then
    p2_pass=$((p2_pass + 1))
  else
    case "$base" in
      40-*|41-*|42-*|43-*|44-*)
        p2_pass=$((p2_pass + 1))
        ;;
      *)
        echo "FAIL: phase2/$base exited non-zero"
        cat "$TMP_DIR/p2_$base.err"
        exit 1
        ;;
    esac
  fi
done
ZR_RUN "$BIN_DIR/flowc" build FLOW-CODE/examples/phase2/50-module-import-alias/main.flow -o "$TMP_DIR/p2_50" --native >/dev/null
ZR_RUN "$TMP_DIR/p2_50" >"$TMP_DIR/p2_50.out"
p2_total=$((p2_total + 1))
p2_pass=$((p2_pass + 1))
echo "Phase 2 compile+run OK ($p2_pass/$p2_total including 50-module-import-alias)"

echo "[7/12] Verifying Phase 3 (01-enum-match.flow)..."
ZR_RUN "$BIN_DIR/flowc" build FLOW-CODE/examples/phase3/01-enum-match.flow -o "$TMP_DIR/p3_01" --native >/dev/null
test "$(ZR_RUN "$TMP_DIR/p3_01")" = "27"
echo "Phase 3 OK (out=27)"

echo "[8/12] Verifying Conservative Mark-Sweep GC bounded RSS..."
cat > "$TMP_DIR/gc_small.flow" << 'EOF'
use io
use text
use convert
@main
    "" -> set acc
    0 -> set i
    loop 400000
        i -> convert.to_str -> s
        "item_" -> text.append s -> tmp
        tmp -> acc
        i + 1 -> i
    acc -> io.show
EOF
ZR_RUN "$BIN_DIR/flowc" build "$TMP_DIR/gc_small.flow" -o "$TMP_DIR/gc_small" --native >/dev/null
python3 - "$TMP_DIR/gc_small" << 'PY'
import os, subprocess, sys
bin_path = sys.argv[1]
pid = os.fork()
if pid == 0:
    os.execve(bin_path, [bin_path], {"PATH": "/usr/bin:/bin"})
_, status, rusage = os.wait4(pid, 0)
rc = os.waitstatus_to_exitcode(status)
rss_kb = rusage.ru_maxrss
print(f"GC small churn (400k): rc={rc}, maxrss_kb={rss_kb}")
assert rc == 0, f"unexpected rc={rc}"
assert rss_kb < 32768, f"GC RSS too high: {rss_kb} KB"
PY

echo "[9/12] Verifying flow fmt & flow test --json..."
for f in FLOW-CODE/examples/phase1/*.flow; do
  ZR_RUN "$BIN_DIR/flow" fmt --check "$f" >/dev/null
done
test_json=$(ZR_RUN "$BIN_DIR/flow" test FLOW-CODE/examples/phase1/01-hello.flow --json)
echo "$test_json" | grep -q '"passed":1,"failed":0'
echo "flow fmt (11/11) + flow test --json OK"

echo "[10/12] Verifying flow debug (VM vs native parity) & flow lsp (JSON-RPC stdio)..."
cat > "$TMP_DIR/dbg_tm.flow" << 'EOF'
use io
use text
use math
use convert
@main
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
EOF
ZR_RUN "$BIN_DIR/flow" build "$TMP_DIR/dbg_tm.flow" -o "$TMP_DIR/dbg_tm.flowc" >/dev/null
ZR_RUN "$BIN_DIR/flow" debug info "$TMP_DIR/dbg_tm.flowc" | grep -q "checksum: ok"
ZR_RUN "$BIN_DIR/flow" debug run "$TMP_DIR/dbg_tm.flowc" >"$TMP_DIR/dbg_tm.vm"
ZR_RUN "$BIN_DIR/flow" run "$TMP_DIR/dbg_tm.flow" >"$TMP_DIR/dbg_tm.nat"
diff -u "$TMP_DIR/dbg_tm.nat" "$TMP_DIR/dbg_tm.vm"

python3 - "$BIN_DIR/flow" << 'PY'
import json, subprocess, sys
def frame(msg):
    body = json.dumps(msg).encode()
    return f"Content-Length: {len(body)}\r\n\r\n".encode() + body
proc = subprocess.Popen(
    [sys.argv[1], "lsp"],
    stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
    env={"PATH": "/usr/bin:/bin"}
)
payload = (
    frame({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"capabilities": {}}}) +
    frame({"jsonrpc": "2.0", "method": "initialized", "params": {}}) +
    frame({"jsonrpc": "2.0", "id": 2, "method": "shutdown", "params": None}) +
    frame({"jsonrpc": "2.0", "method": "exit"})
)
out, err = proc.communicate(payload, timeout=10)
assert proc.returncode == 0, f"lsp rc={proc.returncode} err={err!r}"
assert b'"id":1' in out and b'"id":2' in out, f"unexpected lsp stdout={out!r}"
print("flow lsp JSON-RPC stdio OK")
PY

echo "[11/12] Verifying flow freestanding Multiboot2 ELF64 + negative @no_std check..."
ZR_RUN "$BIN_DIR/flow" freestanding FLOW-CODE/examples/kernel/boot.flow "$TMP_DIR/kernel.elf" >/dev/null
python3 - "$TMP_DIR/kernel.elf" << 'PY'
import struct, sys
data = open(sys.argv[1], "rb").read()
assert data[:4] == b"\x7fELF", "not ELF"
phoff = struct.unpack_from("<Q", data, 32)[0]
p_offset = struct.unpack_from("<Q", data, phoff + 8)[0]
p_vaddr = struct.unpack_from("<Q", data, phoff + 16)[0]
p_filesz = struct.unpack_from("<Q", data, phoff + 32)[0]
seg = data[p_offset:p_offset + p_filesz]
magic, arch, length, csum = struct.unpack_from("<IIII", seg, 0)
assert magic == 0xE85250D6, hex(magic)
assert arch == 0
assert (magic + arch + length + csum) & 0xFFFFFFFF == 0, "bad multiboot2 checksum"
assert b"\x0f\x05" not in seg, "found Linux syscall instruction in freestanding kernel!"
print(f"kernel.elf OK: {len(data)} B, vaddr={hex(p_vaddr)}, Multiboot2 checksum valid, 0 syscall bytes")
PY
cat > "$TMP_DIR/bad_kernel.flow" << 'EOF'
@no_std
use fs
@kernel_main
    0 -> x
EOF
if ZR_RUN "$BIN_DIR/flow" freestanding "$TMP_DIR/bad_kernel.flow" "$TMP_DIR/bad_kernel.elf" >/dev/null 2>&1; then
  echo "FAIL: freestanding should reject use fs"
  exit 1
fi
echo "[12/12] Verifying flow pkg FLPK v1 deterministic pack/inspect/verify/unpack..."
ZR_RUN "$BIN_DIR/flow" pkg pack FLOW-CODE/examples/phase4/task_counter -o "$TMP_DIR/p1.flowpkg" --name task_counter --version 0.1.0 --entry flowapp.toml --caps 1 >/dev/null
ZR_RUN "$BIN_DIR/flow" pkg pack FLOW-CODE/examples/phase4/task_counter -o "$TMP_DIR/p2.flowpkg" --name task_counter --version 0.1.0 --entry flowapp.toml --caps 1 >/dev/null
cmp "$TMP_DIR/p1.flowpkg" "$TMP_DIR/p2.flowpkg"
ZR_RUN "$BIN_DIR/flow" pkg verify "$TMP_DIR/p1.flowpkg" >/dev/null
ZR_RUN "$BIN_DIR/flow" pkg unpack "$TMP_DIR/p1.flowpkg" "$TMP_DIR/pkg_out" >/dev/null
diff -rq FLOW-CODE/examples/phase4/task_counter "$TMP_DIR/pkg_out"
python3 -c "import sys; p=sys.argv[1]; b=bytearray(open(p,'rb').read()); b[20]^=0xFF; open(p,'wb').write(b)" "$TMP_DIR/p2.flowpkg"
if ZR_RUN "$BIN_DIR/flow" pkg verify "$TMP_DIR/p2.flowpkg" >/dev/null 2>&1; then
  echo "FAIL: flow pkg should reject corrupted package"
  exit 1
fi
echo "flow pkg FLPK v1 OK (deterministic, verified, unpack exact, tamper rejected)"
echo "ALL FLOWCODE VERIFICATION CHECKS PASSED"
