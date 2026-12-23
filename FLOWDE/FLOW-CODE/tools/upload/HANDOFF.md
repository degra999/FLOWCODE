# Handoff: AI Studio snapshot and FlowCode

This repository is a separate handoff snapshot. The AI Studio app is at the repository root; the FlowCode source project is under [`FLOW-CODE/`](./FLOW-CODE/). Do not assume it is the same revision as the main FlowCode repository.

## For the next agent

1. Check the current commit, branch, and worktree before editing. Review the AI Studio app and `FLOW-CODE/` independently, then identify how they are intended to work together.
2. Read [`FLOW-CODE/doc/SURAT_WASIAT_PENERUS.md`](./FLOW-CODE/doc/SURAT_WASIAT_PENERUS.md), the architecture/specification, roadmap, feature matrix, and test results before changing FlowCode.
3. Treat AI Studio output as unverified. Compare changes against the checked-in source, run relevant tests, and record actual results. Do not copy this snapshot into the main project wholesale.
4. Keep API keys and local environment files out of commits. Configure secrets locally; never put tokens in source, logs, or handoff messages.
5. This repository is intentionally independent from the main FlowCode repository. Do not merge or push changes to the main project unless the project owner explicitly asks.

The large `FLOW-CODE/target/` build directory is intentionally excluded from Git. Rebuild it as needed from `FLOW-CODE/Cargo.toml`.

## Snapshot verification before handoff

Run on 2026-12-21:

- `RUSTUP_HOME=/home/mrflow/.rustup CARGO_HOME=/home/mrflow/.cargo cargo +stable fmt --manifest-path FLOW-CODE/Cargo.toml -- --check` — passed.
- `RUSTUP_HOME=/home/mrflow/.rustup CARGO_HOME=/home/mrflow/.cargo cargo +stable test --manifest-path FLOW-CODE/Cargo.toml` — failed: 180 passed, 1 failed. The failure is `native_x64_fase7b_slice3_maps_text_convert_lists_zero_rust` in `FLOW-CODE/tests/native_x64.rs`; it reports `unsupported stdlib call in native_x64.flow Slice 2 (mod_id=0, mem_id=1)`. Investigate before relying on this snapshot's full test suite.
- The AI Studio frontend build/lint was not run; its dependencies were not installed.
