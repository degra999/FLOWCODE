#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/../../.." && pwd)"
SRC="$ROOT_DIR/FLOW-CODE/tools/flpk_crypto/flowpkg_crypto.c"
BIN="/tmp/flowpkg_crypto_asan"
SODIUM_INC="$HOME/.local/deps/usr/include"
SODIUM_LIB="$HOME/.local/deps/usr/lib/x86_64-linux-gnu"
OQS_INC="$HOME/.local/oqs/include"
OQS_LIB="$HOME/.local/oqs/lib/liboqs.a"

INC_FLAGS=()
LIB_FLAGS=()
[ -f "$SODIUM_INC/sodium.h" ] && INC_FLAGS+=("-I$SODIUM_INC")
[ -f "$OQS_INC/oqs/oqs.h" ] && INC_FLAGS+=("-I$OQS_INC")
[ -d "$SODIUM_LIB" ] && LIB_FLAGS+=("-L$SODIUM_LIB" "-Wl,-rpath,$SODIUM_LIB")
OQS_ARG="$OQS_LIB"
[ -f "$OQS_ARG" ] || OQS_ARG="-loqs"

gcc -std=c11 -O2 -Wall -Wextra -Wpedantic -fsanitize=address,undefined \
  "${INC_FLAGS[@]}" "$SRC" "$OQS_ARG" "${LIB_FLAGS[@]}" -lsodium -o "$BIN"

TMP="$(mktemp -d /tmp/flpk_crypto_test.XXXXXX)"
trap 'rm -rf "$TMP" "$BIN"' EXIT

echo "=== 1. KAT & Phase 5.6 PQC/AEAD/Argon2id Self-Test ==="
"$BIN" self-test

echo "=== 2. Pack unsigned FLPK v2 task_counter ==="
"$ROOT_DIR/FLOW-CODE/bin/flow" pkg pack "$ROOT_DIR/FLOW-CODE/examples/phase4/task_counter" \
  -o "$TMP/unsigned.flowpkg" --name task_counter --version 0.1.0 \
  --target linux-x86_64 --entry flowapp.toml --caps 1

echo "=== 3. Sign & Verify (1=Ed25519, 2=Hybrid Ed25519+ML-DSA-65, 3=Hybrid Ed25519+SLH-DSA) ==="
for alg in 1 2 3; do
  "$BIN" sign "$alg" "$TMP/unsigned.flowpkg" "$TMP/signed_${alg}.flowpkg" "$TMP/pub_${alg}.bin"
  "$BIN" verify "$TMP/signed_${alg}.flowpkg" "$TMP/pub_${alg}.bin"
  # Flip 1 byte in signature tail and confirm rejection
  python3 - "$TMP/signed_${alg}.flowpkg" "$TMP/tampered_${alg}.flowpkg" << 'PY'
import sys, struct
FNV_OFFSET = 0xcbf29ce484222325
FNV_PRIME = 0x0100000001b3
raw = bytearray(open(sys.argv[1], "rb").read())
raw[-10] ^= 0x01
h = FNV_OFFSET
for x in raw[:-8]:
    h = ((h ^ x) * FNV_PRIME) & 0xFFFFFFFFFFFFFFFF
struct.pack_into("<Q", raw, len(raw) - 8, h)
open(sys.argv[2], "wb").write(raw)
PY
  if "$BIN" verify "$TMP/tampered_${alg}.flowpkg" "$TMP/pub_${alg}.bin" 2>/dev/null; then
    echo "FAIL: tampered alg=$alg accepted!" >&2
    exit 1
  fi
  echo "TAMPER_REJECTED alg_id=$alg OK"
done

echo "=== 4. Trust-Root, Key Rotation & Revocation Lifecycle ==="
K1_OUT="$("$BIN" keygen 2 "$TMP/k1.priv" "$TMP/k1.pub")"
K1_ID="$(echo "$K1_OUT" | sed -n 's/.*key_id=\([0-9a-f]*\).*/\1/p')"
K2_OUT="$("$BIN" keygen 1 "$TMP/k2.priv" "$TMP/k2.pub")"
K2_ID="$(echo "$K2_OUT" | sed -n 's/.*key_id=\([0-9a-f]*\).*/\1/p')"
K3_OUT="$("$BIN" keygen 3 "$TMP/k3.priv" "$TMP/k3.pub")"
"$BIN" sign-key "$TMP/k1.priv" "$TMP/unsigned.flowpkg" "$TMP/s1.flowpkg"
"$BIN" sign-key "$TMP/k2.priv" "$TMP/unsigned.flowpkg" "$TMP/s2.flowpkg"
"$BIN" sign-key "$TMP/k3.priv" "$TMP/unsigned.flowpkg" "$TMP/s3.flowpkg"
"$BIN" trust-add "$TMP/trust.db" "$TMP/k1.pub" "release-key-v1"
"$BIN" trust-add "$TMP/trust.db" "$TMP/k2.pub" "release-key-v2"
"$BIN" trust-list "$TMP/trust.db"
"$BIN" verify-trust "$TMP/s1.flowpkg" "$TMP/trust.db"
"$BIN" verify-trust "$TMP/s2.flowpkg" "$TMP/trust.db"
if "$BIN" verify-trust "$TMP/s3.flowpkg" "$TMP/trust.db" 2>/dev/null; then
  echo "FAIL: untrusted key accepted!" >&2
  exit 1
fi
echo "UNTRUSTED_KEY_REJECTED=OK"
"$BIN" trust-revoke "$TMP/trust.db" "$K1_ID"
if "$BIN" verify-trust "$TMP/s1.flowpkg" "$TMP/trust.db" 2>/dev/null; then
  echo "FAIL: revoked key accepted!" >&2
  exit 1
fi
echo "REVOKED_KEY_REJECTED=OK"
"$BIN" verify-trust "$TMP/s2.flowpkg" "$TMP/trust.db"
echo "KEY_ROTATION_TRUST_LIFECYCLE=OK"

echo "FLPK_CRYPTO_PQC=PASS"
