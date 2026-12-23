#!/bin/sh
set -eu

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(CDPATH= cd -- "$script_dir/../../.." && pwd)
flow_bin=${FLOW_BIN:-"$repo_root/bin/flow"}
: "${HOME:?HOME must be set}"
app_home=${FLOWCODE_APP_HOME:-"$HOME/.local/share/flowcode/apps"}
app_dir=
stage=

usage() {
  printf 'usage: %s install <package.flowpkg> | launch | uninstall\n' "$0" >&2
  exit 2
}

fail() {
  printf 'task-counter app: %s\n' "$1" >&2
  exit 1
}

cleanup_stage() {
  if [ -n "$stage" ] && [ -d "$stage" ]; then
    rm -rf -- "$stage"
  fi
}

validate_app() {
  python3 - "$1" <<'PY'
import pathlib
import sys
import tomllib

root = pathlib.Path(sys.argv[1])
manifest_path = root / "flowapp.toml"
try:
    manifest = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
except (OSError, UnicodeError, tomllib.TOMLDecodeError) as error:
    print(f"invalid app manifest: {error}", file=sys.stderr)
    raise SystemExit(1)

if manifest.get("name") != "task_counter":
    print("unexpected app name; expected task_counter", file=sys.stderr)
    raise SystemExit(1)
if (
    manifest.get("entry") != "main.flow"
    or manifest.get("worker") != "worker.flow"
    or manifest.get("ui") != "ui/app.slint"
):
    print("unsupported task-counter entry, worker, or UI path", file=sys.stderr)
    raise SystemExit(1)
if not (root / "main.flow").is_file() or not (root / "worker.flow").is_file():
    print("task-counter package must contain main.flow and worker.flow", file=sys.stderr)
    raise SystemExit(1)
if not (root / "ui/app.slint").is_file():
    print("task-counter package must contain ui/app.slint", file=sys.stderr)
    raise SystemExit(1)

capabilities = manifest.get("capabilities")
if not isinstance(capabilities, list) or any(not isinstance(value, str) for value in capabilities):
    print("invalid app capabilities list", file=sys.stderr)
    raise SystemExit(1)
if len(set(capabilities)) != len(capabilities):
    print("duplicate app capability", file=sys.stderr)
    raise SystemExit(1)
available = {"stdin", "stdout"}
requested = set(capabilities)
missing = sorted(available - requested)
unsupported = sorted(requested - available)
if missing:
    for capability in missing:
        print(f"unsupported_capability:{capability}", file=sys.stderr)
    raise SystemExit(1)
if unsupported:
    for capability in unsupported:
        print(f"unsupported_capability:{capability}", file=sys.stderr)
    raise SystemExit(1)
PY
}

is_installed_app() {
  [ -d "$app_dir" ] \
    && [ ! -L "$app_dir" ] \
    && [ -f "$app_dir/.flowcode-install" ] \
    && grep -Fqx 'flowcode-task-counter-v1' "$app_dir/.flowcode-install"
}

[ "$#" -ge 1 ] || usage
command=$1
shift

case "$command" in
  install)
    [ "$#" -eq 1 ] || usage
    [ -x "$flow_bin" ] || fail "FlowCode CLI is not executable: $flow_bin"
    case "$app_home" in
      /*) ;;
      *) fail "FLOWCODE_APP_HOME must be an absolute path" ;;
    esac
    [ "$app_home" != "/" ] || fail "refusing to use / as FLOWCODE_APP_HOME"
    mkdir -p "$app_home"
    app_home=$(CDPATH= cd -- "$app_home" && pwd -P)
    app_dir="$app_home/task_counter"
    if [ -e "$app_dir" ] || [ -L "$app_dir" ]; then
      fail "task_counter is already installed; uninstall it before replacing"
    fi
    "$flow_bin" pkg verify "$1"
    package_info=$("$flow_bin" pkg inspect "$1")
    printf '%s\n' "$package_info" | grep -Fqx 'name: task_counter' \
      || fail "package name must be task_counter"
    printf '%s\n' "$package_info" | grep -Eq '^format: FLPK v[12] .*caps=12\)$' \
      || fail "unsupported_capability:package_caps"
    stage=$(mktemp -d "$app_home/.task_counter.install.XXXXXX")
    trap cleanup_stage EXIT
    trap 'exit 129' HUP
    trap 'exit 130' INT
    trap 'exit 143' TERM
    "$flow_bin" pkg unpack "$1" "$stage"
    validate_app "$stage" || fail "package failed task-counter manifest or capability validation"
    printf 'flowcode-task-counter-v1\n' > "$stage/.flowcode-install"
    mv -- "$stage" "$app_dir"
    stage=
    printf 'installed task_counter -> %s\n' "$app_dir"
    ;;
  launch)
    [ "$#" -eq 0 ] || usage
    [ -d "$app_home" ] || fail "no installed applications at $app_home"
    app_home=$(CDPATH= cd -- "$app_home" && pwd -P)
    app_dir="$app_home/task_counter"
    is_installed_app || fail "task_counter is not installed by this controller"
    validate_app "$app_dir" || fail "installed app failed manifest or capability validation"
    FLOWCODE_TASK_COUNTER_APP_DIR="$app_dir" \
      FLOWCODE_TASK_COUNTER_UI_FILE="$app_dir/ui/app.slint" \
      FLOWC_BIN=${FLOWC_BIN:-"$repo_root/bin/flowc"} \
      exec "$script_dir/run.sh"
    ;;
  uninstall)
    [ "$#" -eq 0 ] || usage
    [ -d "$app_home" ] || fail "no installed applications at $app_home"
    app_home=$(CDPATH= cd -- "$app_home" && pwd -P)
    app_dir="$app_home/task_counter"
    is_installed_app || fail "task_counter is not installed by this controller"
    rm -rf -- "$app_dir"
    printf 'uninstalled task_counter from %s\n' "$app_dir"
    ;;
  *)
    usage
    ;;
esac
