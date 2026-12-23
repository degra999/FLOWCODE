import { useEffect, useState } from 'react';
import { Play, Search } from 'lucide-react';
import type { RunResult, WorkspaceFile } from '../types';

interface ExamplesViewProps {
  files: WorkspaceFile[];
}

export function ExamplesView({ files }: ExamplesViewProps) {
  const [query, setQuery] = useState('');
  const [selected, setSelected] = useState<string>(
    files.find((f) => f.path.includes('67-wave32'))?.path || files[0]?.path || '',
  );
  const [content, setContent] = useState('');
  const [loading, setLoading] = useState(false);
  const [running, setRunning] = useState(false);
  const [result, setResult] = useState<RunResult | null>(null);
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    if (!selected && files.length > 0) {
      const preferred = files.find((f) => f.path.includes('67-wave32')) || files[0];
      setSelected(preferred.path);
    }
  }, [files, selected]);

  useEffect(() => {
    if (!selected) return;
    let active = true;
    setLoading(true);
    setErr(null);
    setResult(null);
    fetch(`/api/file?path=${encodeURIComponent(selected)}`)
      .then(async (r) => {
        const d = await r.json();
        if (!r.ok) throw new Error(d.error || 'Failed to read example');
        if (active) setContent(d.content);
      })
      .catch((e: Error) => {
        if (active) setErr(e.message);
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [selected]);

  async function runExample(mode: 'native' | 'wasm' | 'fmt') {
    if (!selected) return;
    setRunning(true);
    setErr(null);
    try {
      const r = await fetch('/api/run', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ path: selected, mode }),
      });
      const d = await r.json();
      if (!r.ok) {
        setErr(d.error || 'Execution failed');
        return;
      }
      setResult(d);
    } catch {
      setErr('Network error while executing example.');
    } finally {
      setRunning(false);
    }
  }

  const filtered = files.filter((f) => f.path.toLowerCase().includes(query.trim().toLowerCase()));
  const isWasmExample = selected.includes('wasm_selfhosted');

  return (
    <div className="space-y-4">
      <div>
        <h1 className="text-2xl font-bold tracking-tight text-slate-900">Examples & Playground</h1>
        <p className="text-sm text-slate-600 mt-1">
          Inspect and execute real <code className="font-mono text-xs text-slate-800">.flow</code> programs with <code className="font-mono text-xs text-slate-800">bin/flowc</code> (native ELF64) or <code className="font-mono text-xs text-slate-800">bin/flow_wasm</code> (Node WebAssembly).
        </p>
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-12 gap-4">
        <aside className="lg:col-span-4 bg-white border border-slate-200 rounded-md overflow-hidden flex flex-col max-h-[600px]">
          <div className="p-2.5 border-b border-slate-200">
            <div className="relative">
              <Search className="w-3.5 h-3.5 text-slate-400 absolute left-2.5 top-1/2 -translate-y-1/2" />
              <input
                type="text"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Search examples..."
                aria-label="Search example files"
                className="w-full pl-8 pr-3 py-1.5 text-xs border border-slate-200 rounded-md focus:outline-none focus:border-slate-400"
              />
            </div>
          </div>
          <div className="overflow-y-auto divide-y divide-slate-100">
            {filtered.map((f) => (
              <button
                key={f.path}
                type="button"
                onClick={() => setSelected(f.path)}
                className={`w-full text-left px-3 py-2 text-xs font-mono cursor-pointer transition-colors ${
                  selected === f.path
                    ? 'bg-slate-900 text-white'
                    : 'text-slate-700 hover:bg-slate-100'
                }`}
              >
                {f.path.replace(/^examples\//, '')}
              </button>
            ))}
          </div>
        </aside>

        <section className="lg:col-span-8 space-y-4">
          <div className="bg-white border border-slate-200 rounded-md overflow-hidden">
            <div className="px-4 py-2.5 border-b border-slate-200 flex flex-wrap items-center justify-between gap-2">
              <span className="text-xs font-mono font-medium text-slate-900 truncate">{selected}</span>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => void runExample('fmt')}
                  disabled={running || !selected}
                  className="px-2.5 py-1.5 text-xs font-medium rounded-md border border-slate-200 text-slate-700 hover:bg-slate-50 disabled:opacity-50 cursor-pointer"
                >
                  Check fmt
                </button>
                {isWasmExample ? (
                  <button
                    type="button"
                    onClick={() => void runExample('wasm')}
                    disabled={running || !selected}
                    className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded-md bg-orange-700 text-white hover:bg-orange-800 disabled:opacity-50 cursor-pointer"
                  >
                    <Play className="w-3.5 h-3.5" />
                    {running ? 'Running...' : 'Run WASM'}
                  </button>
                ) : (
                  <button
                    type="button"
                    onClick={() => void runExample('native')}
                    disabled={running || !selected}
                    className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded-md bg-orange-700 text-white hover:bg-orange-800 disabled:opacity-50 cursor-pointer"
                  >
                    <Play className="w-3.5 h-3.5" />
                    {running ? 'Running...' : 'Compile & Run'}
                  </button>
                )}
              </div>
            </div>
            <pre className="p-4 text-xs font-mono text-slate-800 overflow-x-auto max-h-[360px] bg-slate-50 leading-relaxed">
              {loading ? 'Loading source...' : content}
            </pre>
          </div>

          {err && (
            <div className="border border-red-200 bg-red-50 rounded-md px-4 py-3 text-xs text-red-800">
              {err}
            </div>
          )}

          {result && (
            <div className="bg-white border border-slate-200 rounded-md overflow-hidden">
              <div className="px-4 py-2.5 border-b border-slate-200 flex items-center justify-between gap-2 text-xs">
                <span className="font-mono text-slate-700 truncate">{result.command}</span>
                <span className={`font-semibold tabular-nums shrink-0 ${result.exitCode === 0 ? 'text-emerald-700' : 'text-red-700'}`}>
                  exit {result.exitCode} · {result.durationMs} ms
                </span>
              </div>
              <pre className="p-4 text-xs font-mono text-slate-800 bg-slate-50 whitespace-pre-wrap break-words max-h-56 overflow-y-auto">
                {(result.stdout || '') + (result.stderr ? `\n${result.stderr}` : '') || '(no output)'}
              </pre>
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
