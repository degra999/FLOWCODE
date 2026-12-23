import express from 'express';
import { execFile } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { promisify } from 'node:util';
import { fileURLToPath } from 'node:url';
import { createServer as createViteServer } from 'vite';

const execFileAsync = promisify(execFile);

const PORT = Number.parseInt(process.env.PORT || '3000', 10);
if (!Number.isInteger(PORT) || PORT < 1024 || PORT > 65535) {
  throw new Error('PORT must be an integer between 1024 and 65535');
}
const DASHBOARD_DIR = path.dirname(fileURLToPath(import.meta.url));
const ROOT_DIR = fs.realpathSync(path.resolve(DASHBOARD_DIR, '..'));
const FLOW_DIR = ROOT_DIR;
const FLOW_BIN = path.join(FLOW_DIR, 'target', 'release', 'flowcode');
function getWritableToolHome(configured: string | undefined, fallback: string): string {
  const candidate = configured || fallback;
  try {
    fs.accessSync(candidate, fs.constants.R_OK | fs.constants.W_OK);
    return candidate;
  } catch {
    return fallback;
  }
}

const CARGO_HOME = getWritableToolHome(
  process.env.CARGO_HOME,
  path.join(os.homedir(), '.cargo'),
);
const RUSTUP_HOME = getWritableToolHome(
  process.env.RUSTUP_HOME,
  path.join(os.homedir(), '.rustup'),
);
const CARGO_BIN_DIR = path.join(CARGO_HOME, 'bin');
const CARGO_BIN = fs.existsSync(path.join(CARGO_BIN_DIR, 'cargo'))
  ? path.join(CARGO_BIN_DIR, 'cargo')
  : 'cargo';
const RUSTC_BIN = fs.existsSync(path.join(CARGO_BIN_DIR, 'rustc'))
  ? path.join(CARGO_BIN_DIR, 'rustc')
  : 'rustc';

const TOOL_ENV: NodeJS.ProcessEnv = {
  ...process.env,
  CARGO_HOME,
  RUSTUP_HOME,
  PATH: `${CARGO_BIN_DIR}:${process.env.PATH || ''}`,
};

const IGNORED_DIRS = new Set(['.git', 'dist', 'target', 'node_modules']);
const LOCAL_HOSTS = new Set(['localhost', '127.0.0.1']);
const PRIVATE_EXTENSIONS = new Set(['.der', '.key', '.p12', '.pfx', '.pem']);
const ALLOWED_RUN_MODES = new Set(['run', 'check', 'lex', 'parse']);
const MAX_FILE_BYTES = 300 * 1024;
let commandRunning = false;

interface ParsedMetric {
  group: string;
  label: string;
  medianUs: number;
  meanUs?: number;
  note?: string;
}

interface BenchmarkResult {
  name: string;
  stdout: string;
  stderr: string;
  exitCode: number;
  durationMs: number;
  ranAt: string;
  metrics: ParsedMetric[];
  meta: Record<string, string>;
}

const benchmarkCache = new Map<string, BenchmarkResult>();

function safeResolveFlowPath(relativePath: string): string | null {
  if (!relativePath || typeof relativePath !== 'string') return null;
  const cleaned = relativePath.replace(/^\/+/, '');
  if (!cleaned || cleaned.includes('\0')) return null;
  const segments = cleaned.split(/[\\/]+/);
  if (
    segments.some(
      (segment) =>
        !segment ||
        segment === '..' ||
        IGNORED_DIRS.has(segment) ||
        isPrivateSegment(segment),
    )
  ) {
    return null;
  }
  const resolved = path.resolve(FLOW_DIR, cleaned);
  if (!resolved.startsWith(FLOW_DIR + path.sep)) {
    return null;
  }
  if (!fs.existsSync(resolved)) return null;
  try {
    const canonical = fs.realpathSync(resolved);
    return canonical.startsWith(FLOW_DIR + path.sep) ? canonical : null;
  } catch {
    return null;
  }
}

function isPrivateSegment(segment: string): boolean {
  const name = segment.toLowerCase();
  return (
    name.startsWith('.env') ||
    name === 'uploader.env' ||
    name === '.ssh' ||
    name === '.aws' ||
    name === 'id_rsa' ||
    name === 'id_ed25519' ||
    name === 'credentials.json' ||
    PRIVATE_EXTENSIONS.has(path.extname(name))
  );
}

function getAllowlistedBenches(): string[] {
  const cargoTomlPath = path.join(FLOW_DIR, 'Cargo.toml');
  if (!fs.existsSync(cargoTomlPath)) return [];
  const raw = fs.readFileSync(cargoTomlPath, 'utf8');
  const names: string[] = [];
  const benchRegex = /\[\[bench\]\][\s\S]*?name\s*=\s*"([a-z0-9_]+)"/g;
  let match: RegExpExecArray | null;
  while ((match = benchRegex.exec(raw)) !== null) {
    names.push(match[1]);
  }
  return names;
}

function parseBenchmarkOutput(name: string, stdout: string): { metrics: ParsedMetric[]; meta: Record<string, string> } {
  const metrics: ParsedMetric[] = [];
  const meta: Record<string, string> = {};
  const lines = stdout.split(/\r?\n/);

  if (name === 'vm_vs_interp') {
    let currentGroup = 'default';
    for (const line of lines) {
      const rowMatch = line.match(/^rows=(\d+)\s*\|\s*iterations=(\d+)\s*\|\s*artifact_bytes=(\d+)\s*\|\s*compile=([\d.]+)\s*us\s*\|\s*decode=([\d.]+)\s*us/);
      if (rowMatch) {
        currentGroup = `rows=${rowMatch[1]}`;
        meta[`${currentGroup} artifact`] = `${rowMatch[3]} bytes`;
        meta[`${currentGroup} compile`] = `${rowMatch[4]} us`;
        meta[`${currentGroup} decode`] = `${rowMatch[5]} us`;
        meta[`${currentGroup} iterations`] = rowMatch[2];
        continue;
      }
      const m = line.match(/^([^:]+):\s*median\s+([\d.]+)\s*us\/run\s*\|\s*mean\s+([\d.]+)\s*us\/run/);
      if (m) {
        metrics.push({
          group: currentGroup,
          label: m[1].trim(),
          medianUs: Number(m[2]),
          meanUs: Number(m[3]),
        });
      }
    }
  } else if (name === 'native_x64') {
    for (const line of lines) {
      const compileMatch = line.match(/^FlowCode native compile:\s*([\d.]+)\s*us\s*\|\s*ELF size:\s*(\d+)\s*bytes/);
      if (compileMatch) {
        meta['ELF compile'] = `${compileMatch[1]} us`;
        meta['ELF size'] = `${compileMatch[2]} bytes`;
      }
      const procMatch = line.match(/^(Native process|Rust process)\s+median\/mean:\s*([\d.]+)\/([\d.]+)\s*us\/run/);
      if (procMatch) {
        metrics.push({
          group: 'sum(1..=50000) process',
          label: procMatch[1],
          medianUs: Number(procMatch[2]),
          meanUs: Number(procMatch[3]),
          note: 'Includes process startup',
        });
      }
    }
  } else if (name === 'baseline') {
    let group = 'pipeline';
    for (const line of lines) {
      if (line.startsWith('interpreter layout experiment')) {
        group = 'layout (rows=128)';
        continue;
      }
      const m = line.match(/^([^:]+):\s*median\s+([\d.]+)\s*us\/op\s*\|\s*mean\s+([\d.]+)\s*us\/op/);
      if (m) {
        metrics.push({
          group,
          label: m[1].trim(),
          medianUs: Number(m[2]),
          meanUs: Number(m[3]),
        });
      }
    }
  } else {
    for (const line of lines) {
      const m = line.match(/^([^:]+):\s*median\s+([\d.]+)\s*us(?:\/(?:run|op))?(?:\s*\|\s*mean\s+([\d.]+)\s*us(?:\/(?:run|op))?)?/);
      if (m) {
        metrics.push({
          group: name,
          label: m[1].trim(),
          medianUs: Number(m[2]),
          meanUs: m[3] ? Number(m[3]) : undefined,
        });
      }
    }
  }

  return { metrics, meta };
}

interface RepoFileEntry {
  path: string;
  size: number;
  category: string;
  ext: string;
}

function collectFiles(dir: string, relBase = ''): RepoFileEntry[] {
  const entries: RepoFileEntry[] = [];
  if (!fs.existsSync(dir)) return entries;
  const items = fs.readdirSync(dir, { withFileTypes: true });
  for (const item of items) {
    if (IGNORED_DIRS.has(item.name) || isPrivateSegment(item.name)) continue;
    const rel = relBase ? `${relBase}/${item.name}` : item.name;
    const full = path.join(dir, item.name);
    if (item.isDirectory()) {
      entries.push(...collectFiles(full, rel));
    } else if (item.isFile()) {
      const stat = fs.statSync(full);
      const top = rel.includes('/') ? rel.split('/')[0] : 'root';
      entries.push({
        path: rel,
        size: stat.size,
        category: top,
        ext: path.extname(item.name).toLowerCase(),
      });
    }
  }
  return entries.sort((a, b) => a.path.localeCompare(b.path));
}

async function execSafe(cmd: string, args: string[], cwd: string, timeoutMs = 15000) {
  const started = Date.now();
  try {
    const { stdout, stderr } = await execFileAsync(cmd, args, {
      cwd,
      env: TOOL_ENV,
      timeout: timeoutMs,
      maxBuffer: 2 * 1024 * 1024,
    });
    return {
      stdout: stdout || '',
      stderr: stderr || '',
      exitCode: 0,
      durationMs: Date.now() - started,
    };
  } catch (err: unknown) {
    const e = err as { stdout?: string; stderr?: string; code?: number | string; killed?: boolean; message?: string };
    return {
      stdout: e.stdout || '',
      stderr: e.stderr || (e.killed ? `Timed out after ${timeoutMs}ms` : e.message || 'Command failed'),
      exitCode: typeof e.code === 'number' ? e.code : 1,
      durationMs: Date.now() - started,
    };
  }
}

async function createApp() {
  const app = express();
  app.disable('x-powered-by');
  app.use((req, res, next) => {
    if (!LOCAL_HOSTS.has(req.hostname.toLowerCase())) {
      res.status(403).json({ error: 'This dashboard is available only on localhost' });
      return;
    }

    const origin = req.get('origin');
    if (origin) {
      try {
        const originUrl = new URL(origin);
        if (
          !LOCAL_HOSTS.has(originUrl.hostname.toLowerCase()) ||
          originUrl.host !== req.get('host') ||
          originUrl.protocol !== `${req.protocol}:`
        ) {
          res.status(403).json({ error: 'Cross-origin requests are not allowed' });
          return;
        }
      } catch {
        res.status(403).json({ error: 'Invalid request origin' });
        return;
      }
    }
    next();
  });
  app.use('/api', (_req, res, next) => {
    res.setHeader('Cache-Control', 'no-store');
    next();
  });
  app.use(express.json({ limit: '64kb' }));

  app.get('/api/info', async (_req, res) => {
    try {
      const [rustcRes, cargoRes, gitRes] = await Promise.all([
        execSafe(RUSTC_BIN, ['-vV'], ROOT_DIR, 5000),
        execSafe(CARGO_BIN, ['--version'], ROOT_DIR, 5000),
        execSafe('git', ['log', '-1', '--format=%h|%s|%ci'], FLOW_DIR, 5000),
      ]);

      const rustLines = rustcRes.stdout.split(/\r?\n/);
      const rustVersion = rustLines[0]?.trim() || 'Unavailable';
      const llvmLine = rustLines.find((l) => l.startsWith('LLVM version:'))?.replace('LLVM version:', '').trim() || 'Unknown';
      const hostLine = rustLines.find((l) => l.startsWith('host:'))?.replace('host:', '').trim() || `${os.arch()}-${os.platform()}`;

      const [commitHash = '', commitSubject = '', commitDate = ''] = gitRes.stdout.trim().split('|');
      const files = collectFiles(FLOW_DIR);
      const counts = {
        total: files.length,
        src: files.filter((f) => f.category === 'src').length,
        tests: files.filter((f) => f.category === 'tests').length,
        examples: files.filter((f) => f.category === 'examples' && f.ext === '.flow').length,
        benches: getAllowlistedBenches().length,
      };

      const binExists = fs.existsSync(FLOW_BIN);
      const binSizeBytes = binExists ? fs.statSync(FLOW_BIN).size : 0;

      res.json({
        repo: {
          url: 'https://github.com/flowork-os/FLOW-CODE.git',
          localPath: '.',
          commitHash,
          commitSubject,
          commitDate,
          edition: '2024',
          externalDependencies: 0,
        },
        toolchain: {
          rustc: rustVersion,
          cargo: cargoRes.stdout.trim() || 'Unavailable',
          llvm: llvmLine,
          host: hostLine,
          flowcodeBinaryReady: binExists,
          flowcodeBinaryBytes: binSizeBytes,
        },
        counts,
      });
    } catch (error) {
      res.status(500).json({ error: error instanceof Error ? error.message : 'Failed to inspect environment' });
    }
  });

  app.get('/api/files', (_req, res) => {
    try {
      const files = collectFiles(FLOW_DIR);
      res.json({ files });
    } catch (error) {
      res.status(500).json({ error: error instanceof Error ? error.message : 'Failed to list files' });
    }
  });

  app.get('/api/file', (req, res) => {
    try {
      const relPath = typeof req.query.path === 'string' ? req.query.path : '';
      const resolved = safeResolveFlowPath(relPath);
      if (!resolved || !fs.existsSync(resolved)) {
        res.status(404).json({ error: 'File not found or path not allowed' });
        return;
      }
      const stat = fs.statSync(resolved);
      if (!stat.isFile()) {
        res.status(400).json({ error: 'Path is not a file' });
        return;
      }
      if (stat.size > MAX_FILE_BYTES) {
        res.status(413).json({ error: `File exceeds ${MAX_FILE_BYTES} bytes preview limit` });
        return;
      }
      const content = fs.readFileSync(resolved, 'utf8');
      res.json({ path: relPath, size: stat.size, content });
    } catch (error) {
      res.status(500).json({
        error: error instanceof Error ? error.message : 'Failed to read file',
      });
    }
  });

  app.get('/api/benchmarks', (_req, res) => {
    const benches = getAllowlistedBenches();
    const results: Record<string, BenchmarkResult> = {};
    for (const [k, v] of benchmarkCache.entries()) {
      results[k] = v;
    }
    res.json({ benches, results });
  });

  app.post('/api/run-benchmark', async (req, res) => {
    const name = typeof req.body?.name === 'string' ? req.body.name.trim() : '';
    const allowlist = getAllowlistedBenches();
    if (!allowlist.includes(name)) {
      res.status(400).json({ error: `Invalid benchmark name: ${name}` });
      return;
    }

    if (commandRunning) {
      res.status(409).json({ error: 'Another benchmark or example is already running' });
      return;
    }
    commandRunning = true;
    try {
      const result = await execSafe(CARGO_BIN, ['bench', '--bench', name], FLOW_DIR, 60000);
      const parsed = parseBenchmarkOutput(name, result.stdout);
      const record: BenchmarkResult = {
        name,
        stdout: result.stdout,
        stderr: result.stderr,
        exitCode: result.exitCode,
        durationMs: result.durationMs,
        ranAt: new Date().toISOString(),
        metrics: parsed.metrics,
        meta: parsed.meta,
      };
      if (result.exitCode === 0) {
        benchmarkCache.set(name, record);
      }
      res.json(record);
    } finally {
      commandRunning = false;
    }
  });

  app.post('/api/run-example', async (req, res) => {
    const relPath = typeof req.body?.path === 'string' ? req.body.path.trim() : '';
    const mode = typeof req.body?.mode === 'string' ? req.body.mode.trim() : 'run';

    if (!ALLOWED_RUN_MODES.has(mode)) {
      res.status(400).json({ error: 'Unsupported command mode' });
      return;
    }
    if (!relPath.startsWith('examples/') || !relPath.endsWith('.flow')) {
      res.status(400).json({ error: 'Only .flow files inside examples/ can be executed' });
      return;
    }
    const resolved = safeResolveFlowPath(relPath);
    if (!resolved || !fs.existsSync(resolved)) {
      res.status(404).json({ error: 'Example file not found' });
      return;
    }
    if (!fs.existsSync(FLOW_BIN)) {
      res.status(503).json({ error: 'Release flowcode binary is not built yet' });
      return;
    }

    if (commandRunning) {
      res.status(409).json({ error: 'Another benchmark or example is already running' });
      return;
    }
    commandRunning = true;
    try {
      const result = await execSafe(FLOW_BIN, [mode, resolved], FLOW_DIR, 8000);
      res.json({
        command: `flowcode ${mode} ${relPath}`,
        ...result,
      });
    } finally {
      commandRunning = false;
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
    const distDir = path.join(DASHBOARD_DIR, 'dist');
    app.use(express.static(distDir));
    app.get('*', (_req, res) => {
      res.sendFile(path.join(distDir, 'index.html'));
    });
  }

  app.listen(PORT, '127.0.0.1', () => {
    console.log(`FlowCode vs Rust Lab listening on http://localhost:${PORT}`);
  });
}

createApp().catch((err) => {
  console.error('Failed to start server:', err);
  process.exit(1);
});
