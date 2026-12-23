#!/usr/bin/env bash
set -euo pipefail

EXAMPLE_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
BUILD_DIR="$(mktemp -d "${TMPDIR:-/tmp}/flowcode-ffi-c.XXXXXX")"
trap 'rm -rf -- "$BUILD_DIR"' EXIT

cc -std=c11 -Wall -Wextra -Werror -fPIC -shared \
    "$EXAMPLE_DIR/flow_math.c" \
    -lm \
    -o "$BUILD_DIR/libflow_math.so"

rustc --edition=2024 -D warnings --test "$EXAMPLE_DIR/host.rs" \
    -L "native=$BUILD_DIR" \
    -l dylib=flow_math \
    -o "$BUILD_DIR/ffi-tests"

LD_LIBRARY_PATH="$BUILD_DIR${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" \
    "$BUILD_DIR/ffi-tests"

rustc --edition=2024 -D warnings "$EXAMPLE_DIR/host.rs" \
    -L "native=$BUILD_DIR" \
    -l dylib=flow_math \
    -o "$BUILD_DIR/ffi-demo"

LD_LIBRARY_PATH="$BUILD_DIR${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" \
    "$BUILD_DIR/ffi-demo"
