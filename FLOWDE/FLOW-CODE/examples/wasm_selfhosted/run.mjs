import fs from "node:fs";

const wasmPath = process.argv[2];
if (!wasmPath) {
  console.error("usage: node run.mjs <module.wasm>");
  process.exit(1);
}
const bytes = fs.readFileSync(wasmPath);
const out = [];
let capDenied = null;
const dec = new TextDecoder();
let mem;
const { instance } = await WebAssembly.instantiate(bytes, {
  env: {
    print_i64: (v) => out.push(String(v)),
    print_f64: (bits) => {
      const dv = new DataView(new ArrayBuffer(8));
      dv.setBigInt64(0, bits, true);
      out.push(String(dv.getFloat64(0, true)));
    },
    print_str: (ptr, len) => out.push(dec.decode(new Uint8Array(mem.buffer, ptr, len))),
    unsupported_cap: (ptr, len) => {
      capDenied = dec.decode(new Uint8Array(mem.buffer, ptr, len));
      return -101;
    },
  },
});
mem = instance.exports.memory;
const rc = Number(instance.exports.main());
console.log(JSON.stringify({ rc, out, capDenied }));
