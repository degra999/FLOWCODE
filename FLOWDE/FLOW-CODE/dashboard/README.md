# FlowCode Local Workbench

The local dashboard browses the repository, previews FlowCode examples, and runs allowlisted Cargo benchmarks. It is developer tooling, not a hosted service.

## Requirements

- Node.js 22 or newer
- Rust stable and Cargo
- A release build of FlowCode to execute examples

## Run

From this directory:

```sh
npm install
npm run dev
```

Open `http://127.0.0.1:3000`. To preview the production UI, use `npm run build` followed by `npm start`.

The server binds only to `127.0.0.1`, rejects non-local Host/Origin headers, serializes benchmark/example execution, excludes ignored build output and sensitive files from browsing, and rejects paths whose canonical target is outside the repository. Do not expose it through a network-facing reverse proxy.

Build the example runner before using the Examples view:

```sh
cargo build --release
```

With the development server running, check its local-only API protections with:

```sh
python3 tests/smoke_api.py
```
