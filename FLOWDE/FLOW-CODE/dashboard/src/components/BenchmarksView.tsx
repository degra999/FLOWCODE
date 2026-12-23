import { useState } from 'react';
import { Play, Search } from 'lucide-react';
import type { BenchmarkResult } from '../types';

interface BenchmarksViewProps {
  benches: string[];
  results: Record<string, BenchmarkResult>;
  runningBench: string | null;
  onRunBench: (name: string) => void;
}

export function BenchmarksView({ benches, results, runningBench, onRunBench }: BenchmarksViewProps) {
  const [query, setQuery] = useState('');
  const [selected, setSelected] = useState<string>(benches[0] || 'vm_vs_interp');

  const filtered = benches.filter((b) => b.toLowerCase().includes(query.trim().toLowerCase()));
  const activeName = filtered.includes(selected) ? selected : filtered[0] || selected;
  const activeResult = results[activeName];
  const isRunningActive = runningBench === activeName;

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-semibold tracking-tight text-slate-900">Benchmark Suite</h1>
        <p className="text-sm text-slate-600 mt-1">
          Select any allowlisted target from <span className="font-mono text-slate-800">Cargo.toml</span> and execute it via Cargo.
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
                placeholder="Filter benchmarks..."
                className="w-full pl-8 pr-3 py-1.5 text-xs bg-slate-50 border border-slate-200 rounded-md focus:outline-none focus:ring-2 focus:ring-orange-700/20 focus:border-orange-700"
              />
            </label>
          </div>

          <div className="max-h-[540px] overflow-y-auto divide-y divide-slate-100">
            {filtered.length === 0 ? (
              <div className="p-4 text-xs text-slate-500">No benchmarks match "{query}".</div>
            ) : (
              filtered.map((name) => {
                const res = results[name];
                const isSelected = name === activeName;
                return (
                  <button
                    key={name}
                    type="button"
                    onClick={() => setSelected(name)}
                    className={`w-full text-left px-4 py-2.5 flex items-center justify-between gap-2 text-xs transition-colors cursor-pointer ${
                      isSelected ? 'bg-slate-900 text-white' : 'text-slate-700 hover:bg-slate-50'
                    }`}
                  >
                    <span className="font-mono truncate">{name}</span>
                    {res && (
                      <span className={`font-mono tabular-nums shrink-0 ${isSelected ? 'text-slate-300' : 'text-slate-400'}`}>
                        {(res.durationMs / 1000).toFixed(1)}s
                      </span>
                    )}
                  </button>
                );
              })
            )}
          </div>
        </div>

        <div className="lg:col-span-8 border border-slate-200 bg-white rounded-lg overflow-hidden">
          <div className="flex flex-wrap items-center justify-between gap-4 px-5 py-4 border-b border-slate-200">
            <div className="min-w-0">
              <h2 className="text-base font-semibold text-slate-900 font-mono truncate">{activeName}</h2>
              <div className="text-xs text-slate-500 mt-0.5 font-mono">
                cargo bench --bench {activeName}
              </div>
            </div>
            <button
              type="button"
              onClick={() => onRunBench(activeName)}
              disabled={runningBench !== null || !activeName}
              className="inline-flex items-center gap-2 px-4 py-2 text-xs font-medium rounded-md bg-orange-700 text-white hover:bg-orange-800 disabled:opacity-50 transition-colors whitespace-nowrap shrink-0 cursor-pointer"
            >
              <Play className="w-3.5 h-3.5" />
              {isRunningActive ? 'Running...' : 'Run Benchmark'}
            </button>
          </div>

          <div className="p-5 space-y-5">
            {isRunningActive && (
              <div className="text-xs text-slate-600 font-mono py-8 text-center bg-slate-50 border border-slate-200 rounded-md">
                Running release-mode benchmark target "{activeName}"...
              </div>
            )}

            {!isRunningActive && !activeResult && (
              <div className="py-12 text-center bg-slate-50 border border-slate-200 rounded-md">
                <div className="text-sm font-medium text-slate-800">No measurements yet for {activeName}</div>
                <p className="text-xs text-slate-500 mt-1">Click Run Benchmark to compile and measure on this machine.</p>
              </div>
            )}

            {!isRunningActive && activeResult && (
              <>
                <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-slate-500 font-mono tabular-nums">
                  <span>Exit {activeResult.exitCode}</span>
                  <span aria-hidden="true">·</span>
                  <span>Wall {(activeResult.durationMs / 1000).toFixed(2)}s</span>
                  <span aria-hidden="true">·</span>
                  <span>{new Date(activeResult.ranAt).toLocaleTimeString()}</span>
                </div>

                {activeResult.metrics.length > 0 && (
                  <div className="overflow-x-auto border border-slate-200 rounded-md">
                    <table className="w-full text-xs">
                      <thead className="bg-slate-50 text-slate-600 border-b border-slate-200">
                        <tr>
                          <th className="text-left font-medium px-3 py-2">Group</th>
                          <th className="text-left font-medium px-3 py-2">Target</th>
                          <th className="text-right font-medium px-3 py-2">Median (us)</th>
                          <th className="text-right font-medium px-3 py-2">Mean (us)</th>
                        </tr>
                      </thead>
                      <tbody className="divide-y divide-slate-100">
                        {activeResult.metrics.map((m, idx) => (
                          <tr key={`${m.group}-${m.label}-${idx}`} className="hover:bg-slate-50">
                            <td className="px-3 py-2 font-mono text-slate-500">{m.group}</td>
                            <td className="px-3 py-2 text-slate-900">{m.label}</td>
                            <td className="px-3 py-2 text-right font-mono tabular-nums text-slate-900">
                              {m.medianUs.toFixed(2)}
                            </td>
                            <td className="px-3 py-2 text-right font-mono tabular-nums text-slate-600">
                              {m.meanUs !== undefined ? m.meanUs.toFixed(2) : '—'}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                )}

                <div>
                  <div className="text-xs font-medium text-slate-700 mb-2">Raw Output</div>
                  <pre className="p-4 bg-slate-900 text-slate-100 text-xs rounded-md overflow-x-auto leading-relaxed max-h-[380px]">
                    {activeResult.stdout || '(empty stdout)'}
                  </pre>
                </div>

                {activeResult.stderr.trim() && (
                  <div>
                    <div className="text-xs font-medium text-slate-700 mb-2">Compiler / Stderr Output</div>
                    <pre className="p-4 bg-slate-100 text-slate-700 border border-slate-200 text-xs rounded-md overflow-x-auto leading-relaxed max-h-[200px]">
                      {activeResult.stderr}
                    </pre>
                  </div>
                )}
              </>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
