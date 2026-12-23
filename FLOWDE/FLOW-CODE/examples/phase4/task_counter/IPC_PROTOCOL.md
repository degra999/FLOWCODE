# FlowCode Task Counter — JSON IPC Protocol v1 (Phase 4 Step 4.1)

Canonical newline-delimited JSON (NDJSON) message contract shared between a native Slint host wrapper and the compiled FlowCode worker binary (`worker.flow`).

## Transport & Framing

- **Transport:** Host `stdin`/`stdout` pipes; the host performs blocking worker I/O on a background thread so the Slint event loop remains responsive.
- **Encoding:** UTF-8, one compact JSON object per line terminated by `\n`.
- **UI Frame Budget:** Host never blocks the Slint event loop; each request carries a monotonically increasing `id` (`u64`) for asynchronous response correlation.
- **Capabilities:** `flowapp.toml` declares `["stdin", "stdout"]`, required by the worker's request/response pipes, and the package capability mask must be exactly `12` (bits 2 and 3). The sample app controller rejects mismatched package masks, missing manifest capabilities, and additional capabilities with an `unsupported_capability:<name>` diagnostic. These checks are not an OS sandbox; the native worker runs with the invoking user's privileges.

## Request Envelope (Host → FlowCode Worker)

```json
{"id":1,"event":"init","payload":{}}
{"id":2,"event":"add_task","payload":{}}
{"id":3,"event":"complete_task","payload":{}}
{"id":4,"event":"cancel","payload":{"target_id":2}}
{"id":5,"event":"shutdown","payload":{}}
```

| Field | Type | Required | Description |
|---|---|---|---|
| `id` | `u64` | Yes | Monotonically increasing request identifier |
| `event` | `string` | Yes | Action name (`init`, `add_task`, `complete_task`, `summary`, `cancel`, `shutdown`) |
| `payload` | `object` | Yes | Event-specific arguments (`{}` when empty) |

## Response Envelope (FlowCode Worker → Host)

Success snapshot:

```json
{"id":2,"state":{"total":1,"done":0,"remaining":1,"summary":"total=1 done=0 remaining=1"},"error":null}
```

Structured failure snapshot:

```json
{"id":9,"state":null,"error":"unknown_event:bogus"}
```

| Field | Type | Required | Description |
|---|---|---|---|
| `id` | `u64` | Yes | Matches the originating request `id` |
| `state` | `object \| null` | Yes | Canonical `#CounterState` snapshot plus derived `remaining` and `summary` |
| `error` | `string \| null` | Yes | `null` on success; structured diagnostic string on failure |

## State Schema (`#CounterState`)

| Field | FlowCode Type | JSON Type | Invariant |
|---|---|---|---|
| `total` | `int` | `integer` | `>= 0` |
| `done` | `int` | `integer` | `0 <= done <= total` |
| `remaining` | `int` | `integer` | `total - done` |
| `summary` | `string` | `string` | `"total=$total done=$done remaining=$remaining"` |

## Lifecycle & Shutdown Guarantees

1. The app controller validates the package capability mask and manifest before launch; the host compiles and spawns the declared worker. These manifest checks do not restrict OS privileges.
2. Host sends `init` (`id: 1`) and renders initial snapshot once received.
3. Invalid or unrecognized lines produce structured `invalid_json` or `unknown_event` errors without crashing the worker.
4. On window close, host sends `shutdown`, waits up to two seconds for exit code `0`, and terminates and reaps a worker that does not exit in time.
