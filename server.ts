import express from 'express';
import { execFile } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { promisify } from 'node:util';
import { fileURLToPath } from 'node:url';
import { createServer as createViteServer } from 'vite';
import {
  isSafeRelativeSubpath,
  parseFeatureMatrixCounts,
  parseRoadmapDeferred,
  parseRoadmapOpenPhases,
  parseSha256Sums,
  type BinaryEntry,
} from './src/utils/flowcodeParsers.ts';

const execFileAsync = promisify(execFile);

const PORT = Number.parseInt(process.env.PORT || '3000', 10);
const APP_ROOT = path.dirname(fileURLToPath(import.meta.url));
const FLOW_PARENT = path.join(APP_ROOT, 'FLOWDE');
const FLOW_ROOT = path.join(FLOW_PARENT, 'FLOW-CODE');
const BIN_DIR = path.join(FLOW_ROOT, 'bin');
const FLOW_BIN = path.join(BIN_DIR, 'flow');
const FLOWC_BIN = path.join(BIN_DIR, 'flowc');
const FLOW_WASM_BIN = path.join(BIN_DIR, 'flow_wasm');
const WASM_RUNNER = path.join(FLOW_ROOT, 'examples', 'wasm_selfhosted', 'run.mjs');

const MAX_READ_BYTES = 250 * 1024;
const ALLOWED_DOC_DIRS = new Set(['doc', 'skill']);

interface ToolStatus {
  name: string;
  available: boolean;
  version: string;
}

const TOOL_ENV: NodeJS.ProcessEnv = {
  ...process.env,
  PATH: `${path.join(os.homedir(), '.local', 'bin')}:${process.env.PATH || ''}`,
};

let execLock = false;

async function execSafe(cmd: string, args: string[], cwd: string, timeoutMs = 15000) {
  const start = Date.now();
  try {
    const { stdout, stderr } = await execFileAsync(cmd, args, {
      cwd,
      env: TOOL_ENV,
      timeout: timeoutMs,
      maxBuffer: 1024 * 1024,
    });
    return { stdout: stdout || '', stderr: stderr || '', exitCode: 0, durationMs: Date.now() - start };
  } catch (err: unknown) {
    const e = err as { stdout?: string; stderr?: string; code?: number | string; killed?: boolean; message?: string };
    return {
      stdout: e.stdout || '',
      stderr: e.stderr || (e.killed ? `Timed out after ${timeoutMs}ms` : e.message || 'Command failed'),
      exitCode: typeof e.code === 'number' ? e.code : 1,
      durationMs: Date.now() - start,
    };
  }
}

function safeResolveInFlow(relPath: string): string | null {
  if (!isSafeRelativeSubpath(relPath)) return null;
  const resolved = path.resolve(FLOW_ROOT, relPath);
  if (!resolved.startsWith(FLOW_ROOT + path.sep)) return null;
  if (!fs.existsSync(resolved)) return null;
  try {
    const real = fs.realpathSync(resolved);
    return real.startsWith(FLOW_ROOT + path.sep) ? real : null;
  } catch {
    return null;
  }
}

function listFilesByExt(dir: string, relBase: string, exts: Set<string>): Array<{ path: string; size: number; group: string }> {
  const out: Array<{ path: string; size: number; group: string }> = [];
  if (!fs.existsSync(dir)) return out;
  for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
    const rel = relBase ? `${relBase}/${ent.name}` : ent.name;
    const full = path.join(dir, ent.name);
    if (ent.isDirectory()) {
      out.push(...listFilesByExt(full, rel, exts));
    } else if (ent.isFile() && exts.has(path.extname(ent.name).toLowerCase())) {
      const st = fs.statSync(full);
      const parts = rel.split('/');
      out.push({ path: rel, size: st.size, group: parts.length > 2 ? parts[1] : parts[0] });
    }
  }
  return out.sort((a, b) => a.path.localeCompare(b.path));
}

function getBinaries(): { binaries: BinaryEntry[]; totalBytes: number } {
  const sumsPath = path.join(BIN_DIR, 'SHA256SUMS');
  if (!fs.existsSync(sumsPath)) return { binaries: [], totalBytes: 0 };
  const parsed = parseSha256Sums(fs.readFileSync(sumsPath, 'utf8'));
  let totalBytes = 0;
  const binaries: BinaryEntry[] = parsed.map((row) => {
    const full = path.join(BIN_DIR, row.name);
    const sizeBytes = fs.existsSync(full) ? fs.statSync(full).size : 0;
    totalBytes += sizeBytes;
    return { name: row.name, path: row.path, sha256: row.sha256, sizeBytes };
  });
  return { binaries, totalBytes };
}

async function probeTools(): Promise<ToolStatus[]> {
  const names = ['python3', 'node', 'gcc', 'objdump', 'readelf', 'nasm', 'slint-viewer', 'qemu-system-x86_64'];
  return Promise.all(
    names.map(async (name) => {
      const r = await execSafe(name, ['--version'], FLOW_ROOT, 3000);
      const firstLine = (r.stdout || r.stderr).split(/\r?\n/)[0]?.trim() || '';
      return {
        name,
        available: r.exitCode === 0,
        version: r.exitCode === 0 ? firstLine.slice(0, 64) : 'Not installed',
      };
    }),
  );
}

async function createApp() {
  const app = express();
  app.disable('x-powered-by');
  app.use(express.json({ limit: '64kb' }));
  app.use('/api', (_req, res, next) => {
    res.setHeader('Cache-Control', 'no-store');
    next();
  });

  app.get('/api/overview', async (_req, res) => {
    try {
      const { binaries, totalBytes } = getBinaries();
      const matrixMd = fs.readFileSync(path.join(FLOW_ROOT, 'doc', 'FEATURE_MATRIX.md'), 'utf8');
      const roadmapMd = fs.readFileSync(path.join(FLOW_ROOT, 'doc', 'ROADMAP.md'), 'utf8');
      const summary = parseFeatureMatrixCounts(matrixMd);
      const openPhases = parseRoadmapOpenPhases(roadmapMd);
      const deferredItems = parseRoadmapDeferred(roadmapMd);
      const examples = listFilesByExt(path.join(FLOW_ROOT, 'examples'), 'examples', new Set(['.flow']));
      const tools = await probeTools();

      res.json({
        repo: 'adriancatavaikanhiu-lgtm/FLOWCODE',
        wave: 'Wave 38',
        binaries,
        totalBytes,
        summary,
        openPhaseCount: openPhases.length,
        deferredCount: deferredItems.length,
        exampleCount: examples.length,
        tools,
        highlights: [
          'Wave 38 (Phase 8.3/8.4/8.6/8.8): r13 fuel cache & r14/r15 loop scalar promotion (int_sum -22.7%), plus contiguous flat_i64 & SSE2 paddq (3.83x vs collections.sum, 1.96x L2 SIMD).',
          'Wave 37 (#158 rc.*, #160 refcell.*): Single-thread reference counting with unique-owner mutation & drop invalidation, plus runtime-checked interior mutability (aliasing exclusivity).',
          'Wave 36 (Phase 6 & 5.4): Self-hosted flow_wasm tagged objects, dynamic 2x maps, & mark-sweep GC; bin/flow_pkg audited Ed25519 & trust-root signature verification.',
          'Mandatory gates passed: verify.sh 12/12, conformance.py 83/83 (190/190), fuzz_smoke.py 220/0.',
        ],
      });
    } catch (err) {
      res.status(500).json({ error: err instanceof Error ? err.message : 'Failed to load overview' });
    }
  });

  app.get('/api/roadmap', (_req, res) => {
    try {
      const roadmapMd = fs.readFileSync(path.join(FLOW_ROOT, 'doc', 'ROADMAP.md'), 'utf8');
      const matrixMd = fs.readFileSync(path.join(FLOW_ROOT, 'doc', 'FEATURE_MATRIX.md'), 'utf8');
      res.json({
        summary: parseFeatureMatrixCounts(matrixMd),
        openPhases: parseRoadmapOpenPhases(roadmapMd),
        deferred: parseRoadmapDeferred(roadmapMd),
      });
    } catch (err) {
      res.status(500).json({ error: err instanceof Error ? err.message : 'Failed to load roadmap' });
    }
  });

  app.get('/api/examples', (_req, res) => {
    try {
      const files = listFilesByExt(path.join(FLOW_ROOT, 'examples'), 'examples', new Set(['.flow']));
      res.json({ files });
    } catch (err) {
      res.status(500).json({ error: err instanceof Error ? err.message : 'Failed to list examples' });
    }
  });

  app.get('/api/docs', (_req, res) => {
    try {
      const docs = listFilesByExt(path.join(FLOW_ROOT, 'doc'), 'doc', new Set(['.md']));
      const skills = listFilesByExt(path.join(FLOW_ROOT, 'skill'), 'skill', new Set(['.md']));
      const rootDocs = ['README.md', 'ARCHITECT.md']
        .filter((f) => fs.existsSync(path.join(FLOW_ROOT, f)))
        .map((f) => ({ path: f, size: fs.statSync(path.join(FLOW_ROOT, f)).size, group: 'root' }));
      res.json({ files: [...rootDocs, ...skills, ...docs] });
    } catch (err) {
      res.status(500).json({ error: err instanceof Error ? err.message : 'Failed to list docs' });
    }
  });

  app.get('/api/file', (req, res) => {
    const rel = typeof req.query.path === 'string' ? req.query.path.trim() : '';
    const top = rel.split('/')[0];
    const allowed =
      rel === 'README.md' ||
      rel === 'ARCHITECT.md' ||
      ALLOWED_DOC_DIRS.has(top) ||
      (top === 'examples' && rel.endsWith('.flow'));
    if (!allowed) {
      res.status(403).json({ error: 'Path is not in the allowed workspace directories' });
      return;
    }
    const full = safeResolveInFlow(rel);
    if (!full) {
      res.status(404).json({ error: 'File not found' });
      return;
    }
    const st = fs.statSync(full);
    if (!st.isFile()) {
      res.status(400).json({ error: 'Not a regular file' });
      return;
    }
    if (st.size > MAX_READ_BYTES) {
      res.status(413).json({ error: `File exceeds ${MAX_READ_BYTES} bytes limit` });
      return;
    }
    res.json({ path: rel, size: st.size, content: fs.readFileSync(full, 'utf8') });
  });

  app.post('/api/run', async (req, res) => {
    const rel = typeof req.body?.path === 'string' ? req.body.path.trim() : '';
    const mode = typeof req.body?.mode === 'string' ? req.body.mode.trim() : 'native';
    if (!rel.startsWith('examples/') || !rel.endsWith('.flow')) {
      res.status(400).json({ error: 'Only .flow files under examples/ can be executed' });
      return;
    }
    const full = safeResolveInFlow(rel);
    if (!full) {
      res.status(404).json({ error: 'Example file not found' });
      return;
    }
    if (execLock) {
      res.status(409).json({ error: 'Another toolchain command is currently running' });
      return;
    }
    execLock = true;
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'fc_wb_'));
    try {
      if (mode === 'fmt') {
        const r = await execSafe(FLOW_BIN, ['fmt', full, '--check'], FLOW_ROOT, 8000);
        res.json({ command: `flow fmt ${rel} --check`, ...r });
        return;
      }
      if (mode === 'wasm') {
        const wasmOut = path.join(tmpDir, 'out.wasm');
        const build = await execSafe(FLOW_WASM_BIN, [full, wasmOut], FLOW_ROOT, 8000);
        if (build.exitCode !== 0) {
          res.json({ command: `flow_wasm ${rel}`, ...build });
          return;
        }
        const run = await execSafe('node', [WASM_RUNNER, wasmOut], FLOW_ROOT, 8000);
        const wasmBytes = fs.existsSync(wasmOut) ? fs.statSync(wasmOut).size : 0;
        res.json({
          command: `flow_wasm ${rel} (${wasmBytes} B) -> node`,
          exitCode: run.exitCode,
          stdout: run.stdout,
          stderr: run.stderr,
          durationMs: build.durationMs + run.durationMs,
        });
        return;
      }
      const binOut = path.join(tmpDir, 'prog');
      const build = await execSafe(FLOWC_BIN, ['build', full, '-o', binOut, '--native'], FLOW_ROOT, 10000);
      if (build.exitCode !== 0) {
        res.json({ command: `flowc build ${rel} --native`, ...build });
        return;
      }
      const binBytes = fs.existsSync(binOut) ? fs.statSync(binOut).size : 0;
      const run = await execSafe(binOut, [], FLOW_ROOT, 6000);
      res.json({
        command: `flowc build ${rel} (${binBytes} B ELF64) && run`,
        exitCode: run.exitCode,
        stdout: run.stdout,
        stderr: run.stderr,
        durationMs: build.durationMs + run.durationMs,
      });
    } finally {
      execLock = false;
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });

  app.post('/api/verify', async (_req, res) => {
    if (execLock) {
      res.status(409).json({ error: 'Another toolchain command is currently running' });
      return;
    }
    execLock = true;
    try {
      const start = Date.now();
      const [sums, fmt, testJson, fuzz] = await Promise.all([
        execSafe('sha256sum', ['-c', 'FLOW-CODE/bin/SHA256SUMS'], FLOW_PARENT, 10000),
        execSafe(FLOW_BIN, ['fmt', 'examples/phase1/01-hello.flow', '--check'], FLOW_ROOT, 8000),
        execSafe(FLOW_BIN, ['test', 'examples/phase1/01-hello.flow', '--json'], FLOW_ROOT, 8000),
        execSafe('python3', ['FLOW-CODE/scripts/fuzz_smoke.py'], FLOW_PARENT, 15000),
      ]);
      res.json({
        durationMs: Date.now() - start,
        ranAt: new Date().toISOString(),
        checks: [
          { label: 'SHA-256 Checksums (9/9)', exitCode: sums.exitCode, output: (sums.stdout + sums.stderr).trim() },
          { label: 'flow fmt --check', exitCode: fmt.exitCode, output: (fmt.stdout + fmt.stderr).trim() },
          { label: 'flow test --json', exitCode: testJson.exitCode, output: (testJson.stdout + testJson.stderr).trim() },
          { label: 'fuzz_smoke.py (220 cases)', exitCode: fuzz.exitCode, output: (fuzz.stdout + fuzz.stderr).trim() },
        ],
      });
    } finally {
      execLock = false;
    }
  });

  const isProd = process.env.NODE_ENV === 'production';
  if (!isProd) {
    const vite = await createViteServer({
      server: { middlewareMode: true },
      appType: 'spa',
    });
    app.use(vite.middlewares);
  } else {
    const distDir = path.join(APP_ROOT, 'dist');
    app.use(express.static(distDir));
    app.get('*', (_req, res) => {
      res.sendFile(path.join(distDir, 'index.html'));
    });
  }

  app.listen(PORT, '0.0.0.0', () => {
    console.log(`FlowCode Workbench listening on http://0.0.0.0:${PORT}`);
  });
}

createApp().catch((err) => {
  console.error('Failed to start FlowCode Workbench:', err);
  process.exit(1);
});
