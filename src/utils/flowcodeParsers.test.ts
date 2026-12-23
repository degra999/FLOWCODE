import test from 'node:test';
import assert from 'node:assert/strict';
import {
  classifyBatch,
  formatBytes,
  isSafeRelativeSubpath,
  parseFeatureMatrixCounts,
  parseRoadmapDeferred,
  parseRoadmapOpenPhases,
  parseSha256Sums,
} from './flowcodeParsers';

test('parseFeatureMatrixCounts counts statuses accurately', () => {
  const md = [
    '| `001` | `SUPPORTED` · MVP | cat | desc |',
    '| `002` | `PARTIAL` · v1 | cat | desc |',
    '| `213` | `SUPPORTED` · Wave 32 | cat | desc |',
    '| `214` | `DEFERRED` · / not in MVP | cat | desc |',
    '| `header` | status | cat | desc |',
  ].join('\n');
  assert.deepEqual(parseFeatureMatrixCounts(md), {
    total: 4,
    supported: 2,
    partial: 1,
    deferred: 1,
  });
});

test('parseRoadmapDeferred extracts IDs and batches', () => {
  const md = [
    '- [ ] **Phase 6 residual — WASM parity**',
    '- [ ] `DEFERRED` 025 — Move closures',
    '- [ ] `DEFERRED` 152 — Explicit drop',
    '- [ ] `DEFERRED` 168 — Channel',
    '- [ ] `DEFERRED` 214 — Null raw pointer',
  ].join('\n');
  assert.deepEqual(parseRoadmapDeferred(md), [
    { id: '025', description: 'Move closures', batch: 'B4' },
    { id: '152', description: 'Explicit drop', batch: 'B6' },
    { id: '168', description: 'Channel', batch: 'B7' },
    { id: '214', description: 'Null raw pointer', batch: 'B8' },
  ]);
  assert.equal(parseRoadmapOpenPhases(md).length, 1);
  assert.equal(classifyBatch('999'), 'Other');
});

test('parseSha256Sums parses entries and basename', () => {
  const hash = 'd0e3c1964b0bafe5ef5059bb746b788be916e8605ec5aad8f2c76c70134e67e6';
  const rows = parseSha256Sums(`${hash}  FLOW-CODE/bin/flowc\n`);
  assert.deepEqual(rows, [{ sha256: hash, path: 'FLOW-CODE/bin/flowc', name: 'flowc' }]);
});

test('formatBytes and isSafeRelativeSubpath behave safely', () => {
  assert.equal(formatBytes(512), '512 B');
  assert.equal(formatBytes(4096), '4.0 KiB');
  assert.equal(formatBytes(1730461), '1.65 MiB');
  assert.equal(isSafeRelativeSubpath('examples/phase1/01-hello.flow'), true);
  assert.equal(isSafeRelativeSubpath('../secret'), false);
  assert.equal(isSafeRelativeSubpath('/etc/passwd'), false);
  assert.equal(isSafeRelativeSubpath('a/b\0c'), false);
  assert.equal(isSafeRelativeSubpath(''), false);
});
