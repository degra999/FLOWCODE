#!/bin/sh
set -eu

# FlowCode OS-level sandbox runner (Phase 9 Step 9.6)
# Applies clean environment (env -i), POSIX rlimits (ulimit -t / -v / -f),
# and FlowCode runtime anti-freeze budgets (FLOW_MAX_STEPS / FLOW_MAX_MEM_MB / FLOW_DEADLINE_MS).
#
# Usage:
#   sh FLOW-CODE/scripts/sandbox-run.sh [options] <binary> [-- <args...>]
#
# Options:
#   --max-steps N      Cooperative CPU fuel budget (default: 10000000)
#   --max-mem-mb M     Per-task heap quota in MiB (default: 64)
#   --deadline-ms D    CLOCK_MONOTONIC watchdog deadline in ms (default: 5000)
#   --cpu-sec S        POSIX ulimit -t CPU seconds (default: 5)
#   --as-kb K          POSIX ulimit -v virtual memory KiB (default: 524288)
#   --fsize-blocks B   POSIX ulimit -f max file write blocks (default: 16384)

MAX_STEPS=10000000
MAX_MEM_MB=64
DEADLINE_MS=5000
CPU_SEC=5
AS_KB=524288
FSIZE_BLOCKS=16384

while [ $# -gt 0 ]; do
  case "$1" in
    --max-steps)    MAX_STEPS="$2"; shift 2 ;;
    --max-mem-mb)   MAX_MEM_MB="$2"; shift 2 ;;
    --deadline-ms)  DEADLINE_MS="$2"; shift 2 ;;
    --cpu-sec)      CPU_SEC="$2"; shift 2 ;;
    --as-kb)        AS_KB="$2"; shift 2 ;;
    --fsize-blocks) FSIZE_BLOCKS="$2"; shift 2 ;;
    --)             shift; break ;;
    -*)             echo "sandbox-run: unknown option $1" >&2; exit 2 ;;
    *)              break ;;
  esac
done

if [ $# -lt 1 ]; then
  echo "usage: sandbox-run.sh [options] <binary> [-- <args...>]" >&2
  exit 2
fi

BIN="$1"
shift
if [ $# -gt 0 ] && [ "$1" = "--" ]; then
  shift
fi

if [ ! -x "$BIN" ]; then
  echo "sandbox-run: binary not executable: $BIN" >&2
  exit 2
fi

# Best-effort rlimits (some container runtimes like gVisor may reject RLIMIT_AS updates).
ulimit -t "$CPU_SEC" 2>/dev/null || true
ulimit -v "$AS_KB" 2>/dev/null || true
ulimit -f "$FSIZE_BLOCKS" 2>/dev/null || true

exec env -i \
  PATH=/usr/bin:/bin \
  FLOW_MAX_STEPS="$MAX_STEPS" \
  FLOW_MAX_MEM_MB="$MAX_MEM_MB" \
  FLOW_DEADLINE_MS="$DEADLINE_MS" \
  "$BIN" "$@"
