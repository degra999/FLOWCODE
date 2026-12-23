#!/usr/bin/env bash
set -euo pipefail

PROJECT_ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
ITEMS="${FLOW_MEMORY_ITEMS:-100000}"

if [[ ! "$ITEMS" =~ ^[1-9][0-9]*$ ]]; then
    printf 'FLOW_MEMORY_ITEMS must be a positive decimal integer.\n' >&2
    exit 2
fi

SOURCE_FILE="$(mktemp "${TMPDIR:-/tmp}/flowcode-memory.XXXXXX.flow")"
trap 'rm -f -- "$SOURCE_FILE"' EXIT

python3 - "$SOURCE_FILE" "$ITEMS" <<'PY'
import sys
from pathlib import Path

path = Path(sys.argv[1])
try:
    item_count = int(sys.argv[2])
except ValueError as error:
    raise SystemExit(f"invalid FLOW_MEMORY_ITEMS: {error}")
if item_count > 1_000_000:
    raise SystemExit("FLOW_MEMORY_ITEMS must not exceed 1000000")

items = ", ".join("0" for _ in range(item_count))
path.write_text(
    "use collections\nuse io\n@main\n"
    f"    [{items}] -> collections.count -> io.show\n",
    encoding="utf-8",
)
PY

cd "$PROJECT_ROOT"
cargo build --release
printf 'FlowCode memory workload: %s list elements\n' "$ITEMS"
python3 - "$PROJECT_ROOT/target/release/flowcode" "$SOURCE_FILE" <<'PY'
import resource
import subprocess
import sys

result = subprocess.run([sys.argv[1], "run", sys.argv[2]], check=False)
peak_rss_kib = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
print(f"FlowCode CLI peak RSS: {peak_rss_kib} KiB", file=sys.stderr)
raise SystemExit(result.returncode)
PY
