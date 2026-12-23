import fs from 'node:fs';
import path from 'node:path';
import assert from 'node:assert/strict';

const wasmPath = path.resolve(
  import.meta.dirname,
  'target/wasm32-unknown-unknown/release/flowcode_wasm.wasm',
);
const wasmBytes = fs.readFileSync(wasmPath);
const { instance } = await WebAssembly.instantiate(wasmBytes, {});
const ex = instance.exports;

const encoder = new TextEncoder();
const decoder = new TextDecoder();

function runFlow(source) {
  const bytes = encoder.encode(source);
  const ptr = ex.flow_wasm_alloc(bytes.length);
  new Uint8Array(ex.memory.buffer, ptr, bytes.length).set(bytes);
  const status = ex.flow_wasm_run(ptr, bytes.length);
  ex.flow_wasm_free(ptr, bytes.length);
  const resPtr = ex.flow_wasm_result_ptr();
  const resLen = ex.flow_wasm_result_len();
  const result = decoder.decode(new Uint8Array(ex.memory.buffer, resPtr, resLen));
  return { status, result };
}

assert.equal(ex.flow_wasm_abi_version(), 1);

const hello = runFlow(`
use io

@add a:int b:int
    a + b -> back

@main
    add 20 22 -> total
    "Hello from WASM: $total" -> io.show
`);
assert.equal(hello.status, 0, hello.result);
assert.equal(hello.result, 'Hello from WASM: 42\n');

const denied = runFlow(`
use fs
use io

@main
    fs.exists "secret.txt" | false -> io.show
`);
assert.equal(denied.status, 5, denied.result);
assert.match(denied.result, /CapabilityDenied/);

console.log(
  `WASM bridge OK (${wasmBytes.length} bytes, ABI v${ex.flow_wasm_abi_version()}): stdout=${JSON.stringify(hello.result)}, sandbox_denied=${JSON.stringify(denied.result)}`,
);
