import { spawn } from 'node:child_process';
import readline from 'node:readline';
import assert from 'node:assert/strict';
import path from 'node:path';
import fs from 'node:fs';
import { execFileSync } from 'node:child_process';

const dir = import.meta.dirname;
const flowc = process.env.FLOWC_BIN || path.resolve(dir, '../../../bin/flowc');
const workerSrc = path.join(dir, 'worker.flow');
const workerBin = '/tmp/task_counter_worker';

execFileSync(flowc, ['build', workerSrc, '-o', workerBin, '--native'], {
  env: { PATH: '/usr/bin:/bin' },
  stdio: 'inherit',
});

const proc = spawn(workerBin, [], {
  stdio: ['pipe', 'pipe', 'pipe'],
  env: { PATH: '/usr/bin:/bin' },
});

const rl = readline.createInterface({ input: proc.stdout });
const pending = [];
rl.on('line', (line) => {
  const fn = pending.shift();
  if (fn) fn(JSON.parse(line));
});

function send(msg) {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(`timeout for ${JSON.stringify(msg)}`)), 2000);
    pending.push((res) => {
      clearTimeout(timer);
      resolve(res);
    });
    proc.stdin.write(typeof msg === 'string' ? `${msg}\n` : `${JSON.stringify(msg)}\n`);
  });
}

try {
  const r1 = await send({ id: 1, event: 'init', payload: {} });
  assert.equal(r1.id, 1);
  assert.equal(r1.error, null);
  assert.deepEqual(r1.state, { total: 0, done: 0, remaining: 0, summary: 'total=0 done=0 remaining=0' });

  const r2 = await send({ id: 2, event: 'add_task', payload: {} });
  const r3 = await send({ id: 3, event: 'add_task', payload: {} });
  const r4 = await send({ id: 4, event: 'complete_task', payload: {} });
  assert.deepEqual(r4.state, { total: 2, done: 1, remaining: 1, summary: 'total=2 done=1 remaining=1' });

  const rBad = await send('not-json');
  assert.equal(rBad.error, 'invalid_json');

  const rUnk = await send({ id: 5, event: 'bogus', payload: {} });
  assert.equal(rUnk.id, 5);
  assert.equal(rUnk.error, 'unknown_event');

  const rCancel = await send({ id: 6, event: 'cancel', payload: { target_id: 4 } });
  assert.equal(rCancel.id, 6);
  assert.equal(rCancel.error, null);

  const rShut = await send({ id: 7, event: 'shutdown', payload: {} });
  assert.equal(rShut.id, 7);
  assert.equal(rShut.error, null);

  const exitCode = await new Promise((resolve) => {
    const t = setTimeout(() => {
      proc.kill('SIGKILL');
      resolve(-1);
    }, 500);
    proc.once('exit', (code) => {
      clearTimeout(t);
      resolve(code);
    });
  });
  assert.equal(exitCode, 0);

  // Phase 9 Step 9.5: UI-lane non-blocking heartbeat + isolated runaway worker check
  const runawaySrc = '/tmp/fc_p9_runaway_worker.flow';
  const runawayBin = '/tmp/fc_p9_runaway_worker';
  fs.writeFileSync(runawaySrc, 'use io\n@main\n    0 -> set i\n    loop true\n        i + 1 -> i\n    "unreachable" -> io.show\n');
  execFileSync(flowc, ['build', runawaySrc, '-o', runawayBin, '--native'], {
    env: { PATH: '/usr/bin:/bin' },
    stdio: 'inherit',
  });
  let maxGapMs = 0;
  let ticks = 0;
  let lastTick = performance.now();
  const hb = setInterval(() => {
    const now = performance.now();
    const gap = now - lastTick;
    if (gap > maxGapMs) maxGapMs = gap;
    lastTick = now;
    ticks += 1;
  }, 5);
  const runawayCode = await new Promise((resolve) => {
    const rw = spawn(runawayBin, [], {
      stdio: ['ignore', 'ignore', 'pipe'],
      env: { PATH: '/usr/bin:/bin', FLOW_DEADLINE_MS: '60' },
    });
    let errBuf = '';
    rw.stderr.on('data', (d) => { errBuf += d.toString(); });
    rw.once('exit', (code) => {
      assert.ok(errBuf.includes('watchdog deadline exceeded'), `unexpected stderr: ${errBuf}`);
      resolve(code);
    });
  });
  clearInterval(hb);
  fs.rmSync(runawaySrc, { force: true });
  fs.rmSync(runawayBin, { force: true });
  assert.equal(runawayCode, 98);
  assert.ok(ticks >= 3, `expected >=3 UI heartbeat ticks during runaway worker, got ${ticks}`);
  assert.ok(maxGapMs < 40, `UI loop stalled: maxGapMs=${maxGapMs.toFixed(1)}`);

  console.log(`TASK_COUNTER_IPC_BRIDGE=OK exit=${exitCode} summary=${r4.state.summary} runaway_exit=${runawayCode} ui_ticks=${ticks} max_hb_ms=${maxGapMs.toFixed(1)}`);
} finally {
  if (!proc.killed && proc.exitCode === null) proc.kill('SIGKILL');
  rl.close();
  fs.rmSync(workerBin, { force: true });
}
