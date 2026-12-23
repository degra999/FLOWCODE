# FlowCode Agent Engineering Rules

Rules for every AI agent or contributor modifying FlowCode.

## Before Starting

- **Mandatory environment gate:** Read `doc/REQUIREMENT.md` and run its health check first. If **any** required tool or firmware (`python3`, `binutils`, `gcc`, `node`/`npm`, `qemu-system-x86_64`, **EDK2 OVMF**, `nasm`, `rustc`/`cargo` + `wasm32-unknown-unknown`) is missing, **install it before** modifying code or running roadmap tasks.
- Read `skill/SKILL.md`, `skill/HANDOFF.md`, `ARCHITECT.md`, `doc/ROADMAP.md`, `doc/DONE.md`, `doc/FEATURE_MATRIX.md`, and `doc/TEST_RESULTS.md`.
- Check repository state before editing. Never delete, overwrite, or revert unrelated work.
- Never commit or push secrets, tokens, credentials, `.env*` files, or private data. Use `scripts/push-github.sh` when pushing and inspect staged paths before confirming.

## While Implementing

- Complete the user's request end-to-end when implementation and verification are possible; do not stop at a plan.
- Follow FlowCode's explicit language contract: clarify syntax, types, error behavior, bounds, capabilities, and immutability semantics before adding APIs.
- **Mandatory dependency logging:** Whenever adding, replacing, or upgrading **any** library, package, SDK, component, CLI tool, firmware image, target triple, or external dependency, you **MUST** update `doc/REQUIREMENT.md` in the **exact same change** (Section 1 health check, Section 2 table with exact version & purpose, Section 3 root/non-root install steps, and Section 5 verification command if applicable). Work with undocumented dependencies is **incomplete and fails QC**.
- Keep `ARCHITECT.md` synchronized in the same change whenever adding, modifying, or removing a subsystem, binary, backend, ABI, capability boundary, or data representation.
- Update `doc/FEATURE_MATRIX.md` with honest statuses and concrete test evidence. Do not claim all 221 entries are done while any remain `PARTIAL` or `DEFERRED`.
- Move every verified `[x]` item from `doc/ROADMAP.md` to `doc/DONE.md` so `doc/ROADMAP.md` tracks open work exclusively.
- Keep changes minimal, safe, and predictable. Surface errors explicitly; never mask failures with silent fallbacks.
- Keep all active documentation in `doc/` written in **English** with standardized file names and standalone FlowCode identity.

## Testing & Verification

- Run `sh scripts/verify.sh`, `python3 scripts/conformance.py`, `./bin/flow fmt examples/phase1/01-hello.flow --check`, and `./bin/flow test examples/phase1/01-hello.flow --json` for relevant changes before marking work complete.
- Log every meaningful verification run in `doc/TEST_RESULTS.md` with date, exact command, scope, sizes/hashes, memory numbers, and pass/fail result.
- Never compare VM/debugger timings directly against compiled native ELF64 timings as if they were equivalent. Label execution paths honestly.
- If a fair measurement or hardware test (for example, live QEMU boot) is impossible in the current host, mark it explicitly as pending/untested. Never fabricate numbers, SHA-256 sums, or pass counts.

## Before Finishing

- Confirm `bin/SHA256SUMS` matches `bin/` if any binary was rebuilt.
- Confirm `doc/REQUIREMENT.md` is updated (name, version, install steps, and health check) if **any** library, component, tool, firmware, target, or dependency was added or changed.
- Confirm `doc/ROADMAP.md` has zero `[x]` items and `doc/` contains only English user-facing documentation.
- Confirm no temporary build artifacts or secrets remain in the repository.
- Report concisely what changed, what was verified, and any remaining blockers or untested items.
