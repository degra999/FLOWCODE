import { useEffect, useState } from 'react';
import { FolderGit2, Gauge, LayoutDashboard, Play, Terminal } from 'lucide-react';
import { BenchmarksView } from './components/BenchmarksView';
import { ExamplesView } from './components/ExamplesView';
import { ExplorerView } from './components/ExplorerView';
import { OverviewView } from './components/OverviewView';
import type { BenchmarkResult, NavSection, RepoFileEntry, RepoInfoResponse } from './types';

const NAV_ITEMS: { id: NavSection; label: string; icon: typeof LayoutDashboard }[] = [
  { id: 'overview', label: 'Overview', icon: LayoutDashboard },
  { id: 'benchmarks', label: 'Benchmarks', icon: Gauge },
  { id: 'examples', label: 'Examples', icon: Terminal },
  { id: 'explorer', label: 'Repository', icon: FolderGit2 },
];

export default function App() {
  const [section, setSection] = useState<NavSection>('overview');
  const [info, setInfo] = useState<RepoInfoResponse | null>(null);
  const [infoError, setInfoError] = useState<string | null>(null);
  const [files, setFiles] = useState<RepoFileEntry[]>([]);
  const [benches, setBenches] = useState<string[]>([]);
  const [results, setResults] = useState<Record<string, BenchmarkResult>>({});
  const [runningBench, setRunningBench] = useState<string | null>(null);
  const [benchError, setBenchError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;

    fetch('/api/info')
      .then(async (res) => {
        const data = await res.json();
        if (!res.ok) throw new Error(data.error || 'Failed to read repo info');
        if (active) setInfo(data);
      })
      .catch((err: Error) => {
        if (active) setInfoError(err.message);
      });

    fetch('/api/files')
      .then((res) => res.json())
      .then((data) => {
        if (active && Array.isArray(data.files)) setFiles(data.files);
      })
      .catch(() => {});

    fetch('/api/benchmarks')
      .then((res) => res.json())
      .then((data) => {
        if (!active) return;
        if (Array.isArray(data.benches)) setBenches(data.benches);
        if (data.results && typeof data.results === 'object') setResults(data.results);
      })
      .catch(() => {});

    return () => {
      active = false;
    };
  }, []);

  async function runBenchmark(name: string) {
    setRunningBench(name);
    setBenchError(null);
    try {
      const res = await fetch('/api/run-benchmark', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ name }),
      });
      const data = await res.json();
      if (!res.ok) {
        setBenchError(data.error || `Benchmark ${name} failed`);
        return;
      }
      setResults((prev) => ({ ...prev, [name]: data }));
    } catch {
      setBenchError(`Network error while running ${name}.`);
    } finally {
      setRunningBench(null);
    }
  }

  async function runCoreSuite() {
    const core = ['vm_vs_interp', 'native_x64', 'baseline'];
    for (const name of core) {
      await runBenchmark(name);
    }
  }

  const sectionLabel = NAV_ITEMS.find((i) => i.id === section)?.label || 'Overview';

  return (
    <div className="min-h-screen flex flex-col lg:flex-row bg-slate-50 text-slate-900">
      <aside className="w-full lg:w-60 shrink-0 bg-white border-b lg:border-b-0 lg:border-r border-slate-200 flex flex-col">
        <div className="h-14 px-5 flex items-center border-b border-slate-200">
          <span className="font-display text-sm font-bold tracking-tight text-slate-900 whitespace-nowrap shrink-0">
            FlowCode vs Rust Lab
          </span>
        </div>

        <nav className="flex lg:flex-col gap-1 p-3 overflow-x-auto" aria-label="Workspace navigation">
          {NAV_ITEMS.map((item) => {
            const Icon = item.icon;
            const active = section === item.id;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => setSection(item.id)}
                className={`flex items-center gap-2.5 px-3 py-2 text-xs font-medium rounded-md transition-colors whitespace-nowrap shrink-0 cursor-pointer ${
                  active ? 'bg-slate-900 text-white' : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
                }`}
              >
                <Icon className="w-4 h-4 shrink-0" />
                {item.label}
              </button>
            );
          })}
        </nav>

        <div className="hidden lg:block mt-auto p-5 border-t border-slate-200 text-xs text-slate-500 space-y-1">
          <div className="font-mono text-slate-700 truncate">flowork-os/FLOW-CODE</div>
          <div className="tabular-nums truncate">
            {info ? `${info.toolchain.rustc.replace(/^rustc\s+/, '').split(' ')[0]} · ${info.repo.commitHash}` : 'Local workspace'}
          </div>
        </div>
      </aside>

      <div className="flex-1 min-w-0 flex flex-col">
        <header className="h-14 px-6 bg-white border-b border-slate-200 flex items-center justify-between gap-6">
          <div className="flex items-center gap-2 text-xs text-slate-500 whitespace-nowrap shrink-0">
            <span>FlowCode</span>
            <span aria-hidden="true">/</span>
            <span className="font-medium text-slate-900">{sectionLabel}</span>
          </div>

          <button
            type="button"
            onClick={() => {
              setSection('overview');
              void runCoreSuite();
            }}
            disabled={runningBench !== null}
            className="inline-flex items-center gap-1.5 px-3.5 py-2 text-xs font-medium rounded-md bg-orange-700 text-white hover:bg-orange-800 disabled:opacity-50 transition-colors whitespace-nowrap shrink-0 cursor-pointer"
          >
            <Play className="w-3.5 h-3.5" />
            {runningBench ? `Running ${runningBench}` : 'Run Core Benchmarks'}
          </button>
        </header>

        <main className="flex-1 px-6 py-8 max-w-6xl w-full mx-auto">
          {benchError && (
            <div className="mb-6 border border-red-200 bg-red-50 px-4 py-3 text-xs text-red-800 rounded-md">
              {benchError}
            </div>
          )}

          {section === 'overview' && (
            <OverviewView
              info={info}
              infoError={infoError}
              results={results}
              runningBench={runningBench}
              onRunBench={(name) => void runBenchmark(name)}
              onRunCoreSuite={() => void runCoreSuite()}
              onNavigate={setSection}
            />
          )}

          {section === 'benchmarks' && (
            <BenchmarksView
              benches={benches}
              results={results}
              runningBench={runningBench}
              onRunBench={(name) => void runBenchmark(name)}
            />
          )}

          {section === 'examples' && <ExamplesView files={files} />}

          {section === 'explorer' && <ExplorerView files={files} />}
        </main>
      </div>
    </div>
  );
}
