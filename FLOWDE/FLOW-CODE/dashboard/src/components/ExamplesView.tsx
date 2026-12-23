import { useEffect, useState } from 'react';
import { Play, Search } from 'lucide-react';
import type { RepoFileEntry, RunExampleResult } from '../types';

interface ExamplesViewProps {
  files: RepoFileEntry[];
}

const MODES = ['run', 'check', 'parse', 'lex'] as const;
type RunMode = (typeof MODES)[number];

export function ExamplesView({ files }: ExamplesViewProps) {
  const examples = files.filter((f) => f.category === 'examples' && f.ext === '.flow');
  const [query, setQuery] = useState('');
  const [selectedPath, setSelectedPath] = useState<string>('examples/phase1/11-task-summary.flow');
  const [source, setSource] = useState<string>('');
  const [loadingSource, setLoadingSource] = useState(false);
  const [mode, setMode] = useState<RunMode>('run');
  const [running, setRunning] = useState(false);
  const [runResult, setRunResult] = useState<RunExampleResult | null>(null);
  const [runError, setRunError] = useState<string | null>(null);

  const filtered = examples.filter((f) => f.path.toLowerCase().includes(query.trim().toLowerCase()));
  const activePath = filtered.some((f) => f.path === selectedPath)
    ? selectedPath
    : filtered[0]?.path || selectedPath;

  useEffect(() => {
    if (!activePath) return;
    let cancelled = false;
    setLoadingSource(true);
    setRunResult(null);
    setRunError(null);
    fetch(`/api/file?path=${encodeURIComponent(activePath)}`)
      .then((res) => res.json())
      .then((data) => {
        if (cancelled) return;
        if (data.error) {
          setSource(`Error loading file: ${data.error}`);
        } else {
          setSource(data.content || '');
        }
      })
      .catch(() => {
        if (!cancelled) setSource('Failed to load file contents.');
      })
      .finally(() => {
        if (!cancelled) setLoadingSource(false);
      });
    return () => {
      cancelled = true;
    };
  }, [activePath]);

  async function handleRun() {
    if (!activePath) return;
    setRunning(true);
    setRunError(null);
    try {
      const res = await fetch('/api/run-example', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ path: activePath, mode }),
      });
      const data = await res.json();
      if (!res.ok) {
        setRunError(data.error || 'Failed to execute example');
      } else {
        setRunResult(data);
      }
    } catch {
      setRunError('Request failed while executing example.');
    } finally {
      setRunning(false);
    }
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-semibold tracking-tight text-slate-900">FlowCode Examples Runner</h1>
        <p className="text-sm text-slate-600 mt-1">
          Inspect and run <span className="font-mono text-slate-800">.flow</span> programs using the compiled release binary <span className="font-mono text-slate-800">target/release/flowcode</span>.
        </p>
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-12 gap-6 items-start">
        <div className="lg:col-span-4 border border-slate-200 bg-white rounded-lg overflow-hidden">
          <div className="p-3 border-b border-slate-200">
            <label className="relative block">
              <Search className="w-3.5 h-3.5 text-slate-400 absolute left-3 top-1/2 -translate-y-1/2" />
              <input
                type="text"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Filter examples..."
                className="w-full pl-8 pr-3 py-1.5 text-xs bg-slate-50 border border-slate-200 rounded-md focus:outline-none focus:ring-2 focus:ring-orange-700/20 focus:border-orange-700"
              />
            </label>
          </div>
          <div className="max-h-[580px] overflow-y-auto divide-y divide-slate-100">
            {filtered.map((item) => {
              const shortPath = item.path.replace(/^examples\//, '');
              const isSelected = item.path === activePath;
              return (
                <button
                  key={item.path}
                  type="button"
                  onClick={() => setSelectedPath(item.path)}
                  className={`w-full text-left px-4 py-2.5 text-xs font-mono truncate transition-colors cursor-pointer ${
                    isSelected ? 'bg-slate-900 text-white' : 'text-slate-700 hover:bg-slate-50'
                  }`}
                >
                  {shortPath}
                </button>
              );
            })}
          </div>
        </div>

        <div className="lg:col-span-8 space-y-4">
          <div className="border border-slate-200 bg-white rounded-lg overflow-hidden">
            <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-3 border-b border-slate-200">
              <div className="text-xs font-mono text-slate-800 truncate min-w-0">{activePath}</div>
              <div className="flex items-center gap-2 shrink-0">
                <div className="flex items-center gap-0.5 p-0.5 bg-slate-100 rounded-md">
                  {MODES.map((m) => (
                    <button
                      key={m}
                      type="button"
                      onClick={() => setMode(m)}
                      className={`px-2.5 py-1 text-xs font-mono rounded transition-colors whitespace-nowrap cursor-pointer ${
                        mode === m ? 'bg-white text-slate-900 shadow-xs' : 'text-slate-600 hover:text-slate-900'
                      }`}
                    >
                      {m}
                    </button>
                  ))}
                </div>
                <button
                  type="button"
                  onClick={handleRun}
                  disabled={running}
                  className="inline-flex items-center gap-1.5 px-3.5 py-1.5 text-xs font-medium rounded-md bg-orange-700 text-white hover:bg-orange-800 disabled:opacity-50 transition-colors whitespace-nowrap cursor-pointer"
                >
                  <Play className="w-3.5 h-3.5" />
                  {running ? 'Running...' : 'Execute'}
                </button>
              </div>
            </div>

            <pre className="p-4 bg-slate-900 text-slate-100 text-xs overflow-x-auto leading-relaxed max-h-[340px]">
              {loadingSource ? 'Loading source...' : source}
            </pre>
          </div>

          {runError && (
            <div className="border border-red-200 bg-red-50 px-4 py-3 text-xs text-red-800 rounded-lg">
              {runError}
            </div>
          )}

          {runResult && (
            <div className="border border-slate-200 bg-white rounded-lg overflow-hidden">
              <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-2.5 border-b border-slate-200 text-xs font-mono">
                <span className="text-slate-800 truncate">{runResult.command}</span>
                <span className="text-slate-500 tabular-nums whitespace-nowrap">
                  Exit {runResult.exitCode} · {runResult.durationMs} ms
                </span>
              </div>
              <pre className="p-4 bg-slate-950 text-slate-100 text-xs overflow-x-auto leading-relaxed max-h-[260px]">
                {runResult.stdout || '(no stdout)'}
              </pre>
              {runResult.stderr.trim() && (
                <pre className="p-4 border-t border-slate-200 bg-slate-50 text-red-700 text-xs overflow-x-auto leading-relaxed max-h-[180px]">
                  {runResult.stderr}
                </pre>
              )}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
