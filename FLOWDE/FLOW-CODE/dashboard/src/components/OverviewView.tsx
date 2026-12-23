import { Play, Terminal, FolderGit2, Scale } from 'lucide-react';
import type { BenchmarkResult, NavSection, RepoInfoResponse } from '../types';

interface OverviewViewProps {
  info: RepoInfoResponse | null;
  infoError: string | null;
  results: Record<string, BenchmarkResult>;
  runningBench: string | null;
  onRunBench: (name: string) => void;
  onRunCoreSuite: () => void;
  onNavigate: (section: NavSection) => void;
}

function formatBytes(bytes: number): string {
  if (bytes === 0) return '0 B';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

function groupMetrics(metrics: BenchmarkResult['metrics']) {
  const groups = new Map<string, BenchmarkResult['metrics']>();
  for (const m of metrics) {
    const existing = groups.get(m.group) || [];
    existing.push(m);
    groups.set(m.group, existing);
  }
  return Array.from(groups.entries());
}

export function OverviewView({
  info,
  infoError,
  results,
  runningBench,
  onRunBench,
  onRunCoreSuite,
  onNavigate,
}: OverviewViewProps) {
  const coreBenchmarks = [
    {
      name: 'vm_vs_interp',
      title: 'BytecodeV1 VM vs AST Interpreter vs Rust',
      summary: 'Compares 11-task-summary.flow across 2 and 128 task rows with output parity checks.',
    },
    {
      name: 'native_x64',
      title: 'FlowCode Native ELF64 vs Rust Executable',
      summary: 'Compiles sum(1..=50000) to raw Linux x86-64 ELF64 and times child process execution.',
    },
    {
      name: 'baseline',
      title: 'Compiler Pipeline & Runtime Baseline',
      summary: 'Measures lexer, parser, type checker, loop runtime, and AoS vs SoA traversal.',
    },
  ];

  const hasAnyResult = coreBenchmarks.some((b) => results[b.name]);

  return (
    <div className="space-y-8">
      <div className="flex flex-col gap-2 max-w-3xl">
        <h1 className="text-2xl sm:text-3xl font-semibold tracking-tight text-slate-900 text-balance">
          FlowCode Repository and Rust Comparison Workbench
        </h1>
        <p className="text-sm leading-relaxed text-slate-600">
          Running from this repository root, the workbench lets you browse source files, execute examples, and run release-mode benchmarks on this machine.
        </p>
      </div>

      {infoError ? (
        <div className="border border-red-200 bg-red-50 px-5 py-4 text-sm text-red-800 rounded-lg">
          {infoError}
        </div>
      ) : (
        <section className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-4 border border-slate-200 bg-white rounded-lg divide-y md:divide-y-0 md:divide-x divide-slate-200">
          <div className="p-5">
            <div className="text-xs font-medium text-slate-500">Rust Compiler</div>
            <div className="mt-1.5 text-base font-semibold text-slate-900 font-mono tabular-nums truncate">
              {info ? info.toolchain.rustc.replace(/^rustc\s+/, '').split(' ')[0] : '—'}
            </div>
            <div className="mt-1 text-xs text-slate-500 truncate">
              {info ? `LLVM ${info.toolchain.llvm} · ${info.toolchain.host}` : 'Loading toolchain'}
            </div>
          </div>

          <div className="p-5">
            <div className="text-xs font-medium text-slate-500">Repository Commit</div>
            <div className="mt-1.5 text-base font-semibold text-slate-900 font-mono tabular-nums">
              {info ? info.repo.commitHash || '—' : '—'}
            </div>
            <div className="mt-1 text-xs text-slate-500 truncate">
              {info ? `Rust ${info.repo.edition} · ${info.repo.externalDependencies} external crates` : 'Loading repository'}
            </div>
          </div>

          <div className="p-5">
            <div className="text-xs font-medium text-slate-500">FlowCode Release Binary</div>
            <div className="mt-1.5 text-base font-semibold text-slate-900 font-mono tabular-nums">
              {info
                ? info.toolchain.flowcodeBinaryReady
                  ? formatBytes(info.toolchain.flowcodeBinaryBytes)
                  : 'Not built'
                : '—'}
            </div>
            <div className="mt-1 text-xs text-slate-500 truncate">
              {info
                ? info.toolchain.flowcodeBinaryReady
                  ? 'target/release/flowcode'
                  : 'Run cargo build --release'
                : 'Checking build'}
            </div>
          </div>

          <div className="p-5">
            <div className="text-xs font-medium text-slate-500">Indexed Sources</div>
            <div className="mt-1.5 text-base font-semibold text-slate-900 font-mono tabular-nums">
              {info ? `${info.counts.total} files` : '—'}
            </div>
            <div className="mt-1 text-xs text-slate-500 truncate">
              {info
                ? `${info.counts.src} src · ${info.counts.examples} examples · ${info.counts.benches} benches`
                : 'Scanning directory'}
            </div>
          </div>
        </section>
      )}

      <section className="space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-4 border-b border-slate-200 pb-3">
          <div>
            <h2 className="text-lg font-semibold text-slate-900">Core Comparisons</h2>
            <p className="text-xs text-slate-500 mt-0.5">
              Measured live via <span className="font-mono">cargo bench --bench &lt;target&gt;</span> inside this repository.
            </p>
          </div>
          <button
            type="button"
            onClick={onRunCoreSuite}
            disabled={runningBench !== null}
            className="inline-flex items-center gap-2 px-4 py-2 text-xs font-medium rounded-md bg-orange-700 text-white hover:bg-orange-800 disabled:opacity-50 transition-colors whitespace-nowrap shrink-0 cursor-pointer"
          >
            <Play className="w-3.5 h-3.5" />
            {runningBench ? `Running ${runningBench}...` : hasAnyResult ? 'Re-run Core Suite' : 'Run Core Suite'}
          </button>
        </div>

        <div className="grid grid-cols-1 gap-4">
          {coreBenchmarks.map((bench) => {
            const res = results[bench.name];
            const isRunning = runningBench === bench.name;
            const grouped = res ? groupMetrics(res.metrics) : [];

            return (
              <article key={bench.name} className="border border-slate-200 bg-white rounded-lg overflow-hidden">
                <div className="flex flex-wrap items-start justify-between gap-4 px-5 py-4 border-b border-slate-100">
                  <div className="min-w-0">
                    <h3 className="text-sm font-semibold text-slate-900">{bench.title}</h3>
                    <p className="text-xs text-slate-500 mt-1">{bench.summary}</p>
                    <div className="flex flex-wrap items-center gap-2 text-xs text-slate-500 mt-2 font-mono">
                      <span>benches/{bench.name}.rs</span>
                      {res && (
                        <>
                          <span aria-hidden="true">·</span>
                          <span className="tabular-nums">Exit {res.exitCode}</span>
                          <span aria-hidden="true">·</span>
                          <span className="tabular-nums">{(res.durationMs / 1000).toFixed(2)}s wall time</span>
                        </>
                      )}
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={() => onRunBench(bench.name)}
                    disabled={runningBench !== null}
                    className="px-3 py-1.5 text-xs font-medium rounded-md border border-slate-300 bg-white text-slate-700 hover:bg-slate-50 disabled:opacity-50 transition-colors whitespace-nowrap shrink-0 cursor-pointer"
                  >
                    {isRunning ? 'Running...' : res ? 'Run Again' : 'Run Benchmark'}
                  </button>
                </div>

                {isRunning && !res && (
                  <div className="px-5 py-6 text-xs text-slate-500 font-mono">
                    Executing cargo bench --bench {bench.name} in this repository...
                  </div>
                )}

                {res && grouped.length > 0 && (
                  <div className="px-5 py-4 space-y-5">
                    {Object.keys(res.meta).length > 0 && (
                      <div className="flex flex-wrap items-center gap-x-5 gap-y-1 text-xs text-slate-600 font-mono tabular-nums">
                        {Object.entries(res.meta).map(([k, v]) => (
                          <span key={k}>
                            <span className="text-slate-400">{k}:</span> {v}
                          </span>
                        ))}
                      </div>
                    )}

                    <div className="space-y-5">
                      {grouped.map(([groupName, rows]) => {
                        const maxVal = Math.max(...rows.map((r) => r.medianUs), 0.01);
                        return (
                          <div key={groupName} className="space-y-2.5">
                            <div className="text-xs font-medium text-slate-700 font-mono">{groupName}</div>
                            <div className="space-y-2">
                              {rows.map((row) => {
                                const widthPct = Math.max((row.medianUs / maxVal) * 100, 1.5);
                                const isRust = row.label.toLowerCase().includes('rust');
                                return (
                                  <div key={`${groupName}-${row.label}`} className="grid grid-cols-12 items-center gap-3 text-xs">
                                    <div className="col-span-5 sm:col-span-4 text-slate-700 truncate">{row.label}</div>
                                    <div className="col-span-4 sm:col-span-5 bg-slate-100 h-2.5 rounded-sm overflow-hidden">
                                      <div
                                        className={`h-full rounded-sm transition-all duration-300 ${
                                          isRust ? 'bg-orange-700' : 'bg-slate-800'
                                        }`}
                                        style={{ width: `${widthPct}%` }}
                                      />
                                    </div>
                                    <div className="col-span-3 text-right font-mono tabular-nums text-slate-900 whitespace-nowrap">
                                      {row.medianUs.toFixed(2)} us
                                    </div>
                                  </div>
                                );
                              })}
                            </div>
                          </div>
                        );
                      })}
                    </div>

                    <details className="pt-2 border-t border-slate-100">
                      <summary className="text-xs text-slate-500 hover:text-slate-800 cursor-pointer select-none">
                        View raw stdout
                      </summary>
                      <pre className="mt-2 p-3 bg-slate-900 text-slate-100 text-xs rounded-md overflow-x-auto leading-relaxed">
                        {res.stdout || res.stderr || 'No output'}
                      </pre>
                    </details>
                  </div>
                )}

                {res && grouped.length === 0 && (
                  <div className="px-5 py-4">
                    <pre className="p-3 bg-slate-900 text-slate-100 text-xs rounded-md overflow-x-auto leading-relaxed">
                      {res.stdout || res.stderr || 'No output'}
                    </pre>
                  </div>
                )}
              </article>
            );
          })}
        </div>
      </section>

      <section className="grid grid-cols-1 md:grid-cols-3 gap-4 pt-2">
        <button
          type="button"
          onClick={() => onNavigate('benchmarks')}
          className="text-left p-5 border border-slate-200 bg-white rounded-lg hover:border-slate-300 transition-colors cursor-pointer"
        >
          <Scale className="w-4 h-4 text-slate-700" />
          <div className="mt-3 text-sm font-semibold text-slate-900">All {info?.counts.benches ?? ''} Benchmarks</div>
          <p className="mt-1 text-xs text-slate-500 leading-relaxed">
            Run any registered harness target from Cargo.toml and inspect raw timings.
          </p>
        </button>

        <button
          type="button"
          onClick={() => onNavigate('examples')}
          className="text-left p-5 border border-slate-200 bg-white rounded-lg hover:border-slate-300 transition-colors cursor-pointer"
        >
          <Terminal className="w-4 h-4 text-slate-700" />
          <div className="mt-3 text-sm font-semibold text-slate-900">Run FlowCode Examples</div>
          <p className="mt-1 text-xs text-slate-500 leading-relaxed">
            Execute, type-check, lex, or parse any .flow program with the release binary.
          </p>
        </button>

        <button
          type="button"
          onClick={() => onNavigate('explorer')}
          className="text-left p-5 border border-slate-200 bg-white rounded-lg hover:border-slate-300 transition-colors cursor-pointer"
        >
          <FolderGit2 className="w-4 h-4 text-slate-700" />
          <div className="mt-3 text-sm font-semibold text-slate-900">Browse Repository</div>
          <p className="mt-1 text-xs text-slate-500 leading-relaxed">
            Read README.md, ARCHITECT.md, compiler_fc/, src/, tests/, and specs locally.
          </p>
        </button>
      </section>
    </div>
  );
}
