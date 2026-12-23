#!/usr/bin/env bash
set -euo pipefail

PROJECT_ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
ENV_FILE="${UPLOADER_ENV_FILE:-$PROJECT_ROOT/uploader.env}"
COMMIT_MESSAGE="${1:-}"

if [[ -z "$COMMIT_MESSAGE" ]]; then
    printf 'Usage: %s "commit message"\n' "$0" >&2
    exit 2
fi

if [[ ! -r "$ENV_FILE" ]]; then
    printf 'Cannot read uploader settings file: %s\n' "$ENV_FILE" >&2
    exit 1
fi

read_env_value() {
    local key="$1"
    awk -F= -v wanted_key="$key" '
        {
            key = $1
            gsub(/^[ \t]+|[ \t]+$/, "", key)
            if (key == wanted_key) {
                value = substr($0, index($0, "=") + 1)
                gsub(/^[ \t]+|[ \t\r]+$/, "", value)
                if (value ~ /^".*"$/ || value ~ /^'\''.*'\''$/) {
                    value = substr(value, 2, length(value) - 2)
                }
                print value
                exit
            }
        }
    ' "$ENV_FILE"
}

# Parse values without sourcing the file, which could execute arbitrary shell code.
REPO_URL="$(read_env_value GITHUB_REPO_URL)"
GITHUB_TOKEN="$(read_env_value GITHUB_TOKEN)"

if [[ ! "$REPO_URL" =~ ^https://github\.com/[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+(\.git)?/?$ ]] \
    && [[ ! "$REPO_URL" =~ ^git@github\.com:[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+(\.git)?$ ]]; then
    printf 'GITHUB_REPO_URL must be a GitHub HTTPS or SSH repository URL without embedded credentials.\n' >&2
    exit 1
fi

if [[ "$REPO_URL" == https://* && -z "$GITHUB_TOKEN" ]]; then
    printf 'GITHUB_TOKEN is required for HTTPS pushes.\n' >&2
    exit 1
fi

if ! git -C "$PROJECT_ROOT" rev-parse --show-toplevel >/dev/null 2>&1; then
    git -C "$PROJECT_ROOT" init --initial-branch=main
fi

REPO_ROOT="$(git -C "$PROJECT_ROOT" rev-parse --show-toplevel)"
if [[ "$REPO_ROOT" != "$PROJECT_ROOT" ]]; then
    printf 'Refusing to push: project directory is nested inside another Git repository.\n' >&2
    exit 1
fi

if git -C "$PROJECT_ROOT" remote get-url origin >/dev/null 2>&1; then
    CURRENT_URL="$(git -C "$PROJECT_ROOT" remote get-url origin)"
    if [[ "$CURRENT_URL" != "$REPO_URL" ]]; then
        printf 'The configured origin differs from GITHUB_REPO_URL; update it manually before pushing.\n' >&2
        exit 1
    fi
else
    git -C "$PROJECT_ROOT" remote add origin "$REPO_URL"
fi

git -C "$PROJECT_ROOT" add -A -- . \
    ':(exclude)doc/ROADMAP.md' \
    ':(exclude)doc/GOLDENRULES.md' \
    ':(exclude)ROADMAP.md' \
    ':(exclude)GOLDENRULES.md'

while IFS= read -r path; do
    case "$path" in
        .env|.env.*|uploader.env|*/.env|*/.env.*|*/uploader.env)
            printf 'Refusing to push ignored secret/config file: %s\n' "$path" >&2
            exit 1
            ;;
        ROADMAP.md|GOLDENRULES.md|doc/ROADMAP.md|doc/GOLDENRULES.md)
            printf 'Refusing to push local-only planning file: %s\n' "$path" >&2
            exit 1
            ;;
    esac
done < <(git -C "$PROJECT_ROOT" diff --cached --name-only)

if git -C "$PROJECT_ROOT" diff --cached --quiet; then
    printf 'No changes to commit.\n'
    exit 0
fi

printf 'Changes staged for commit:\n'
git -C "$PROJECT_ROOT" diff --cached --stat
printf '\nReview the staged paths with `git status --short` before continuing.\n'
printf 'Type PUSH to commit and push to %s: ' "$REPO_URL"
read -r confirmation
if [[ "$confirmation" != "PUSH" ]]; then
    printf 'Cancelled. Staged changes were left in place.\n'
    exit 1
fi

git -C "$PROJECT_ROOT" commit -m "$COMMIT_MESSAGE"
if [[ "$REPO_URL" == https://* ]]; then
    ASKPASS_FILE="$(mktemp)"
    chmod 700 "$ASKPASS_FILE"
    trap 'rm -f -- "$ASKPASS_FILE"' EXIT
    cat > "$ASKPASS_FILE" <<'ASKPASS'
#!/usr/bin/env bash
case "$1" in
    *Username*) printf '%s\n' 'x-access-token' ;;
    *Password*) printf '%s\n' "${GITHUB_TOKEN:?GITHUB_TOKEN is required}" ;;
    *) exit 1 ;;
esac
ASKPASS
    GIT_ASKPASS="$ASKPASS_FILE" \
        GIT_TERMINAL_PROMPT=0 \
        GITHUB_TOKEN="$GITHUB_TOKEN" \
        git -C "$PROJECT_ROOT" push --set-upstream origin HEAD
else
    git -C "$PROJECT_ROOT" push --set-upstream origin HEAD
fi
