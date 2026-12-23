#!/usr/bin/env python3
"""Upload the project working tree to a GitHub repository through its REST API."""

from __future__ import annotations

import argparse
import base64
import fnmatch
import json
import os
import re
import stat
import sys
import urllib.error
import urllib.parse
import urllib.request
from dataclasses import dataclass
from pathlib import Path


PROJECT_ROOT = Path(__file__).resolve().parent
API_ROOT = "https://api.github.com"
MAX_BLOB_SIZE = 100 * 1024 * 1024


@dataclass(frozen=True)
class UploadFile:
    path: str
    local_path: Path
    mode: str
    size: int


@dataclass(frozen=True)
class IgnoreRule:
    base: str
    pattern: str
    negated: bool
    directory_only: bool
    has_slash: bool


class UploadError(Exception):
    def __init__(self, message: str, status_code: int | None = None):
        super().__init__(message)
        self.status_code = status_code


def read_env_file(path: Path) -> dict[str, str]:
    values: dict[str, str] = {}
    try:
        lines = path.read_text(encoding="utf-8").splitlines()
    except OSError as error:
        raise UploadError(f"Cannot read uploader settings file: {path}") from error

    for line in lines:
        line = line.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        key, value = line.split("=", 1)
        key = key.strip()
        value = value.strip()
        if value.startswith(("'", '"')) and value.endswith(value[0]):
            value = value[1:-1]
        if key:
            values[key] = value
    return values


def repository_owner_name(repo_url: str) -> tuple[str, str]:
    https_match = re.fullmatch(
        r"https://github\.com/([A-Za-z0-9_.-]+)/([A-Za-z0-9_.-]+?)(?:\.git)?/?",
        repo_url,
    )
    ssh_match = re.fullmatch(
        r"git@github\.com:([A-Za-z0-9_.-]+)/([A-Za-z0-9_.-]+?)(?:\.git)?",
        repo_url,
    )
    match = https_match or ssh_match
    if not match:
        raise UploadError(
            "GITHUB_REPO_URL must be a GitHub HTTPS or SSH repository URL."
        )
    return match.group(1), match.group(2)


def destination_prefix(value: str) -> str:
    if not value:
        return ""
    if value.startswith("/"):
        raise UploadError("GITHUB_DESTINATION_PATH must be a relative repository path.")
    parts = value.replace("\\", "/").split("/")
    if any(part in ("", ".", "..") for part in parts):
        raise UploadError("GITHUB_DESTINATION_PATH contains an invalid path component.")
    return "/".join(parts) + "/"


def raise_walk_error(error: OSError) -> None:
    raise error


def read_ignore_rules(path: Path, base: str) -> list[IgnoreRule]:
    try:
        lines = path.read_text(encoding="utf-8").splitlines()
    except OSError as error:
        raise UploadError(f"Cannot read ignore rules {path}: {error}") from error

    rules = []
    for line in lines:
        if not line or line.startswith("#"):
            continue
        negated = line.startswith("!")
        pattern = line[1:] if negated else line
        if not pattern:
            continue
        directory_only = pattern.endswith("/")
        pattern = pattern.rstrip("/")
        anchored = pattern.startswith("/")
        pattern = pattern.lstrip("/")
        if not pattern:
            continue
        rules.append(
            IgnoreRule(
                base=base,
                pattern=pattern,
                negated=negated,
                directory_only=directory_only,
                has_slash=anchored or "/" in pattern,
            )
        )
    return rules


def rule_matches(rule: IgnoreRule, relative_path: str, is_directory: bool) -> bool:
    if rule.base:
        if relative_path == rule.base:
            path_from_base = ""
        elif relative_path.startswith(rule.base + "/"):
            path_from_base = relative_path[len(rule.base) + 1 :]
        else:
            return False
    else:
        path_from_base = relative_path
    if not path_from_base:
        return False

    components = path_from_base.split("/")
    candidates = [
        ("/".join(components[:index]), index < len(components) or is_directory)
        for index in range(1, len(components) + 1)
    ]
    for candidate, candidate_is_directory in candidates:
        if rule.directory_only and not candidate_is_directory:
            continue
        if rule.has_slash:
            matches = fnmatch.fnmatchcase(candidate, rule.pattern)
        else:
            matches = fnmatch.fnmatchcase(candidate.rsplit("/", 1)[-1], rule.pattern)
        if matches:
            return True
    return False


def is_ignored(relative_path: str, is_directory: bool, rules: list[IgnoreRule]) -> bool:
    ignored = False
    for rule in rules:
        if rule_matches(rule, relative_path, is_directory):
            ignored = not rule.negated
    return ignored


def collect_files(root: Path, prefix: str) -> list[UploadFile]:
    files: list[UploadFile] = []
    inherited_rules: dict[str, list[IgnoreRule]] = {"": []}
    for directory, directory_names, file_names in os.walk(
        root, topdown=True, followlinks=False, onerror=raise_walk_error
    ):
        current = Path(directory)
        directory_relative = current.relative_to(root).as_posix()
        if directory_relative == ".":
            directory_relative = ""
        rules = list(inherited_rules.get(directory_relative, []))
        local_ignore = current / ".gitignore"
        if local_ignore.is_file():
            rules.extend(read_ignore_rules(local_ignore, directory_relative))
        inherited_rules[directory_relative] = rules

        kept_directories: list[str] = []
        for name in directory_names:
            path = current / name
            if name == ".git":
                continue
            if path.is_symlink():
                file_names.append(name)
            elif not is_ignored(
                (Path(directory_relative) / name).as_posix()
                if directory_relative
                else name,
                True,
                rules,
            ):
                kept_directories.append(name)
                child_relative = (
                    (Path(directory_relative) / name).as_posix()
                    if directory_relative
                    else name
                )
                inherited_rules[child_relative] = rules
        directory_names[:] = kept_directories

        for name in file_names:
            local_path = current / name
            relative = local_path.relative_to(root).as_posix()
            if relative == "uploader.env":
                continue
            if name != ".gitignore" and is_ignored(relative, False, rules):
                continue

            try:
                file_stat = local_path.lstat()
            except OSError as error:
                raise UploadError(f"Cannot inspect {relative}: {error}") from error

            if stat.S_ISLNK(file_stat.st_mode):
                mode = "120000"
                size = len(os.fsencode(os.readlink(local_path)))
            elif stat.S_ISREG(file_stat.st_mode):
                mode = "100755" if file_stat.st_mode & 0o111 else "100644"
                size = file_stat.st_size
            else:
                continue

            if size > MAX_BLOB_SIZE:
                raise UploadError(
                    f"{relative} exceeds GitHub's 100 MiB API blob limit."
                )
            files.append(
                UploadFile(
                    path=prefix + relative,
                    local_path=local_path,
                    mode=mode,
                    size=size,
                )
            )
    return sorted(files, key=lambda item: item.path)


class GitHubApi:
    def __init__(self, token: str, owner: str, repo: str):
        self.token = token
        self.repo_api = (
            f"{API_ROOT}/repos/{urllib.parse.quote(owner, safe='')}/"
            f"{urllib.parse.quote(repo, safe='')}"
        )

    def request(self, method: str, path: str, payload: dict | None = None) -> dict:
        body = None if payload is None else json.dumps(payload).encode("utf-8")
        request = urllib.request.Request(
            self.repo_api + path,
            data=body,
            method=method,
            headers={
                "Accept": "application/vnd.github+json",
                "Authorization": f"Bearer {self.token}",
                "Content-Type": "application/json",
                "User-Agent": "FlowCode-project-uploader",
                "X-GitHub-Api-Version": "2022-11-28",
            },
        )
        try:
            with urllib.request.urlopen(request, timeout=60) as response:
                content = response.read()
        except urllib.error.HTTPError as error:
            content = error.read()
            try:
                message = json.loads(content).get("message", str(error))
            except (json.JSONDecodeError, AttributeError):
                message = str(error)
            raise UploadError(
                f"GitHub API returned HTTP {error.code}: {message}",
                status_code=error.code,
            ) from error
        except urllib.error.URLError as error:
            raise UploadError(f"GitHub API request failed: {error.reason}") from error

        if not content:
            return {}
        try:
            result = json.loads(content)
        except json.JSONDecodeError as error:
            raise UploadError("GitHub API returned invalid JSON.") from error
        if not isinstance(result, dict):
            raise UploadError("GitHub API returned an unexpected response.")
        return result


def upload(
    api: GitHubApi, files: list[UploadFile], branch_override: str, commit_message: str
) -> str:
    repository = api.request("GET", "")
    branch = branch_override or repository.get("default_branch") or "main"
    encoded_branch = urllib.parse.quote(branch, safe="")

    try:
        api.request("GET", f"/git/ref/heads/{encoded_branch}")
    except UploadError as error:
        if error.status_code != 404:
            raise
        reference_exists = False
    else:
        reference_exists = True

    tree_entries = []
    for item in files:
        try:
            data = (
                os.fsencode(os.readlink(item.local_path))
                if item.mode == "120000"
                else item.local_path.read_bytes()
            )
        except OSError as error:
            raise UploadError(f"Cannot read {item.path}: {error}") from error

        blob = api.request(
            "POST",
            "/git/blobs",
            {
                "content": base64.b64encode(data).decode("ascii"),
                "encoding": "base64",
            },
        )
        tree_entries.append(
            {
                "path": item.path,
                "mode": item.mode,
                "type": "blob",
                "sha": blob["sha"],
            }
        )
        print(f"Uploaded blob: {item.path}")

    tree = api.request("POST", "/git/trees", {"tree": tree_entries})

    commit_payload: dict = {
        "message": commit_message,
        "tree": tree["sha"],
        "parents": [],
    }
    commit = api.request("POST", "/git/commits", commit_payload)
    if reference_exists:
        api.request(
            "PATCH",
            f"/git/refs/heads/{encoded_branch}",
            {"sha": commit["sha"], "force": True},
        )
    else:
        try:
            api.request(
                "POST",
                "/git/refs",
                {"ref": f"refs/heads/{branch}", "sha": commit["sha"]},
            )
        except UploadError as error:
            if error.status_code != 422 or "reference already exists" not in str(error).lower():
                raise
            api.request(
                "PATCH",
                f"/git/refs/heads/{encoded_branch}",
                {"sha": commit["sha"], "force": True},
            )
    return branch


def main() -> int:
    parser = argparse.ArgumentParser(
        description=(
            "Upload all working-tree files to the configured GitHub repository "
            "through the GitHub REST API. Only the root uploader.env is excluded."
        )
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="list files and totals without contacting GitHub",
    )
    parser.add_argument(
        "--message",
        default="Upload project snapshot",
        help="commit message (default: %(default)s)",
    )
    args = parser.parse_args()

    try:
        env_path = Path(
            os.environ.get("UPLOADER_ENV_FILE", str(PROJECT_ROOT / "uploader.env"))
        )
        settings = read_env_file(env_path)
        repo_url = settings.get("GITHUB_REPO_URL", "")
        token = settings.get("GITHUB_TOKEN", "")
        if not repo_url:
            raise UploadError("GITHUB_REPO_URL is missing from uploader.env.")
        if not token and not args.dry_run:
            raise UploadError("GITHUB_TOKEN is missing from uploader.env.")

        owner, repo = repository_owner_name(repo_url)
        prefix = destination_prefix(settings.get("GITHUB_DESTINATION_PATH", ""))
        files = collect_files(PROJECT_ROOT, prefix)
        total_size = sum(item.size for item in files)

        print(f"Repository: {owner}/{repo}")
        print(f"Destination: {prefix or '/'}")
        print(f"Files: {len(files)} | Total size: {total_size:,} bytes")
        print("Excluded: root uploader.env and .git metadata")
        print("Files to upload:")
        for item in files:
            print(f"  {item.path}")

        if args.dry_run:
            return 0
        if not files:
            print("No files to upload.")
            return 0
        print(
            "WARNING: this replaces the entire branch snapshot; remote-only files "
            "will disappear from the branch."
        )
        if input("Type REPLACE to replace the branch snapshot and upload: ") != "REPLACE":
            print("Cancelled; nothing was uploaded.")
            return 1

        api = GitHubApi(token, owner, repo)
        branch = upload(api, files, settings.get("GITHUB_BRANCH", ""), args.message)
        print(f"Upload complete on branch {branch}.")
        return 0
    except (UploadError, OSError) as error:
        print(f"Upload failed: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
