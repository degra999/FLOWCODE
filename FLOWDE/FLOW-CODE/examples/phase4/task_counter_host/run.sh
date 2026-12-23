#!/bin/sh
set -eu

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(CDPATH= cd -- "$script_dir/../../.." && pwd)
flowc_bin=${FLOWC_BIN:-"$repo_root/bin/flowc"}
app_dir=${FLOWCODE_TASK_COUNTER_APP_DIR:-"$script_dir/../task_counter"}
app_dir=$(CDPATH= cd -- "$app_dir" && pwd)
worker_src="$app_dir/worker.flow"
ui_file="$app_dir/ui/app.slint"
worker_bin=$(mktemp "${TMPDIR:-/tmp}/flowcode-task-counter.XXXXXX")
trap 'rm -f "$worker_bin"' EXIT HUP INT TERM

if [ ! -x "$flowc_bin" ]; then
  printf 'FlowCode compiler is not executable: %s\n' "$flowc_bin" >&2
  exit 1
fi
if [ ! -f "$worker_src" ] || [ ! -f "$ui_file" ]; then
  printf 'Task-counter app is missing worker or UI files: %s\n' "$app_dir" >&2
  exit 1
fi

"$flowc_bin" build "$worker_src" -o "$worker_bin" --native
export FLOWCODE_TASK_COUNTER_WORKER="$worker_bin"
export FLOWCODE_TASK_COUNTER_UI_FILE="$ui_file"
export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"
if [ -z "${RUSTUP_HOME:-}" ] || [ ! -w "$RUSTUP_HOME" ]; then
  RUSTUP_HOME="$HOME/.rustup"
fi
if [ -z "${CARGO_HOME:-}" ] || [ ! -w "$CARGO_HOME" ]; then
  CARGO_HOME="$HOME/.cargo"
fi
export RUSTUP_HOME CARGO_HOME
cargo run --locked --manifest-path "$script_dir/Cargo.toml"
