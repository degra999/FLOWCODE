#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/../../.." && pwd)"
FLOW_BIN="$ROOT_DIR/FLOW-CODE/bin/flow"
FFI_SRC="$ROOT_DIR/FLOW-CODE/tools/ffi_runtime/flowcode_ffi.c"
TEST_SRC="$ROOT_DIR/FLOW-CODE/tools/ffi_runtime/test_embed.c"
OUT_DIR="/tmp/flowcode_ffi_build"
rm -rf "$OUT_DIR"
mkdir -p "$OUT_DIR"
trap 'rm -rf "$OUT_DIR"' EXIT

# Build static & shared libraries strictly warning-free under C11
gcc -std=c11 -O2 -fPIC -Wall -Wextra -Wpedantic -Werror -c "$FFI_SRC" -o "$OUT_DIR/flowcode_ffi.o"
ar rcs "$OUT_DIR/libflowcode_ffi.a" "$OUT_DIR/flowcode_ffi.o"
gcc -shared -o "$OUT_DIR/libflowcode_ffi.so" "$OUT_DIR/flowcode_ffi.o"

# Build ASan/UBSan test executable linked against static lib
gcc -std=c11 -O2 -Wall -Wextra -Wpedantic -Werror -fsanitize=address,undefined \
  "$FFI_SRC" "$TEST_SRC" -o "$OUT_DIR/test_embed"

# Emit real FLWC v1, FLWC v2, and BIT_PROCESS artifacts using active self-hosted bin/flowc
FLOWC_BIN="$ROOT_DIR/FLOW-CODE/bin/flowc"
export FLOW_BIN_DIR="$ROOT_DIR/FLOW-CODE/bin"
"$FLOWC_BIN" "$ROOT_DIR/FLOW-CODE/examples/phase1/01-hello.flow" "$OUT_DIR/hello.flowc"
"$FLOWC_BIN" "$ROOT_DIR/FLOW-CODE/examples/phase3/01-enum-match.flow" "$OUT_DIR/enum.flowc"
cat > "$OUT_DIR/proc.flow" << 'EOF'
use io
use sys

@main
    ["/bin/true"] -> cmd
    cmd -> sys.run -> _
    "ok" -> io.show
EOF
"$FLOWC_BIN" "$OUT_DIR/proc.flow" "$OUT_DIR/proc.flowc"

"$OUT_DIR/test_embed" "$OUT_DIR/hello.flowc" "$OUT_DIR/enum.flowc" "$OUT_DIR/proc.flowc"
