#!/usr/bin/env python3
"""Run bounded AFL++ QEMU-mode campaigns against the shipped FlowCode tools."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


REPO = Path(__file__).resolve().parent.parent
FLOW = REPO / "bin" / "flow"
FLOWC = REPO / "bin" / "flowc"
APP = REPO / "examples" / "phase4" / "task_counter"


def copy_sources(corpus: Path, roots: list[Path], limit: int = 64) -> int:
    corpus.mkdir(parents=True, exist_ok=True)
    count = 0
    for root in roots:
        for source in sorted(root.rglob("*.flow")):
            if source.is_symlink() or source.stat().st_size > 256 * 1024:
                continue
            shutil.copyfile(source, corpus / f"seed-{count:04d}.flow")
            count += 1
            if count >= limit:
                return count
    if count == 0:
        raise RuntimeError(f"no FlowCode source seeds found for {corpus}")
    return count


def prepare_corpora(root: Path, env: dict[str, str]) -> dict[str, Path]:
    corpora = {name: root / "corpus" / name for name in ("parser", "artifact", "package", "freestanding")}

    copy_sources(
        corpora["parser"],
        [REPO / "examples" / "phase1", REPO / "examples" / "phase2"],
    )
    copy_sources(
        corpora["freestanding"],
        [REPO / "examples" / "kernel"],
    )

    corpora["artifact"].mkdir(parents=True, exist_ok=True)
    artifact_count = 0
    for source in sorted((REPO / "examples" / "phase1").glob("*.flow")):
        output = corpora["artifact"] / f"seed-{artifact_count:04d}.flowc"
        result = subprocess.run(
            [str(FLOWC), "build", str(source), "-o", str(output)],
            cwd=REPO,
            env=env,
            capture_output=True,
        )
        if result.returncode == 0:
            artifact_count += 1
    if artifact_count == 0:
        raise RuntimeError("could not generate any valid FLWC artifact seeds")

    corpora["package"].mkdir(parents=True, exist_ok=True)
    package_count = 0
    for version in range(8):
        output = corpora["package"] / f"seed-{version:04d}.flowpkg"
        result = subprocess.run(
            [
                str(FLOW),
                "pkg",
                "pack",
                str(APP),
                "-o",
                str(output),
                "--name",
                f"fuzz-{version}",
                "--version",
                "0.1.0",
                "--entry",
                "flowapp.toml",
                "--caps",
                str(version % 2),
            ],
            cwd=REPO,
            env=env,
            capture_output=True,
        )
        if result.returncode == 0:
            package_count += 1
    if package_count == 0:
        raise RuntimeError("could not generate any valid FLPK package seeds")

    print(
        "AFL_CORPORA_READY "
        f"parser={len(list(corpora['parser'].iterdir()))} "
        f"artifact={artifact_count} package={package_count} "
        f"freestanding={len(list(corpora['freestanding'].iterdir()))}"
    )
    return corpora


def read_stat(stats: Path, key: str) -> int:
    for line in stats.read_text(encoding="utf-8").splitlines():
        name, separator, value = line.partition(":")
        if separator and name.strip() == key:
            return int(value.strip())
    raise RuntimeError(f"AFL++ did not report {key} in {stats}")


def run_campaign(
    name: str,
    corpus: Path,
    output: Path,
    duration: int,
    target: list[str],
    env: dict[str, str],
) -> None:
    output.parent.mkdir(parents=True, exist_ok=True)
    command = [
        "afl-fuzz",
        "-Q",
        "-i",
        str(corpus),
        "-o",
        str(output),
        "-V",
        str(duration),
        "-m",
        "none",
        "--",
        *target,
    ]
    result = subprocess.run(command, cwd=REPO, env=env, text=True, capture_output=True)
    if result.returncode:
        raise RuntimeError(
            f"AFL++ campaign {name} failed ({result.returncode})\n"
            f"stdout:\n{result.stdout[-4000:]}\nstderr:\n{result.stderr[-4000:]}"
        )

    stats = output / "default" / "fuzzer_stats"
    execs = read_stat(stats, "execs_done")
    crashes = read_stat(stats, "saved_crashes")
    corpus = read_stat(stats, "corpus_count")
    hangs = read_stat(stats, "saved_hangs")
    print(f"AFL_CAMPAIGN={name} execs={execs} corpus={corpus} crashes={crashes} hangs={hangs}")
    if execs == 0:
        raise RuntimeError(f"AFL++ campaign {name} executed no test cases")
    if crashes or hangs:
        raise RuntimeError(
            f"AFL++ campaign {name} found {crashes} crash(es) and {hangs} hang(s); see {output}"
        )


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--duration", type=int, default=300, help="seconds per parser campaign")
    parser.add_argument("--out-dir", type=Path, required=True, help="directory for corpora and findings")
    parser.add_argument("--prepare-only", action="store_true", help="build seed corpora without AFL++")
    args = parser.parse_args()
    if args.duration < 1:
        parser.error("--duration must be positive")
    if not FLOW.is_file() or not FLOWC.is_file():
        raise RuntimeError("run this script from a checkout containing bin/flow and bin/flowc")
    args.out_dir.resolve().mkdir(parents=True, exist_ok=True)
    run_root = Path(tempfile.mkdtemp(prefix="afl-", dir=args.out_dir.resolve()))
    env = os.environ.copy()
    env.pop("USE_TGREP", None)
    env.pop("USE_BUILTIN_RIPGREP", None)
    path_entries = [str(REPO / "bin"), "/usr/bin", "/bin"]
    if env.get("AFL_PATH"):
        path_entries.append(env["AFL_PATH"])
    env.update(
        {
            "PATH": os.pathsep.join(path_entries),
            "FLOW_BIN_DIR": str(REPO / "bin"),
            "AFL_NO_UI": "1",
            "AFL_SKIP_CPUFREQ": "1",
        }
    )
    corpora = prepare_corpora(run_root, env)
    if args.prepare_only:
        print(f"AFL_PREPARE_ONLY=PASS output={run_root}")
        return 0

    afl_path = shutil.which("afl-fuzz", path=env["PATH"])
    if not afl_path:
        raise RuntimeError("afl-fuzz is required; install AFL++ with QEMU-mode support")
    qemu_trace = Path(env.get("AFL_PATH", "")) / "afl-qemu-trace"
    if not qemu_trace.is_file():
        raise RuntimeError(f"AFL++ QEMU instrumentation is missing: {qemu_trace}")

    campaigns = {
        "parser": [str(FLOWC), "check", "@@"],
        "artifact": [str(FLOW), "debug", "info", "@@"],
        "package": [str(FLOW), "pkg", "verify", "@@"],
        "freestanding": [
            str(FLOW),
            "freestanding",
            "@@",
            str(run_root / "freestanding-output.elf"),
        ],
    }
    for name, target in campaigns.items():
        run_campaign(
            name,
            corpora[name],
            run_root / "findings" / name,
            args.duration,
            target,
            env,
        )
    print(f"AFL_COVERAGE_FUZZ=PASS output={run_root}")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, RuntimeError, ValueError) as error:
        print(f"AFL_COVERAGE_FUZZ=FAIL {error}", file=sys.stderr)
        sys.exit(1)
