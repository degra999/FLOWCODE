import { useEffect, useState } from 'react';
import { BookOpen, LayoutDashboard, ListChecks, Terminal } from 'lucide-react';
import { DocsView } from './components/DocsView';
import { ExamplesView } from './components/ExamplesView';
import { OverviewView } from './components/OverviewView';
import { RoadmapView } from './components/RoadmapView';
import type { NavSection, OverviewResponse, RoadmapResponse, VerifyResponse, WorkspaceFile } from './types';

const NAV_ITEMS: Array<{ id: NavSection; label: string; icon: typeof LayoutDashboard }> = [
  { id: 'overview', label: 'Overview', icon: LayoutDashboard },
  { id: 'roadmap', label: 'Roadmap', icon: ListChecks },
  { id: 'examples', label: 'Examples', icon: Terminal },
  { id: 'docs', label: 'Docs & Skills', icon: BookOpen },
];

export default function App() {
  const [section, setSection] = useState<NavSection>('overview');
  const [overview, setOverview] = useState<OverviewResponse | null>(null);
  const [overviewError, setOverviewError] = useState<string | null>(null);
  const [roadmap, setRoadmap] = useState<RoadmapResponse | null>(null);
  const [examples, setExamples] = useState<WorkspaceFile[]>([]);
  const [docs, setDocs] = useState<WorkspaceFile[]>([]);
  const [verifyResult, setVerifyResult] = useState<VerifyResponse | null>(null);
  const [verifying, setVerifying] = useState(false);

  useEffect(() => {
    let active = true;
    fetch('/api/overview')
      .then(async (r) => {
        const d = await r.json();
        if (!r.ok) throw new Error(d.error || 'Failed to load overview');
        if (active) setOverview(d);
      })
      .catch((e: Error) => {
        if (active) setOverviewError(e.message);
      });

    fetch('/api/roadmap')
      .then((r) => r.json())
      .then((d) => {
        if (active && d && Array.isArray(d.deferred)) setRoadmap(d);
      })
      .catch(() => {});

    fetch('/api/examples')
      .then((r) => r.json())
      .then((d) => {
        if (active && Array.isArray(d.files)) setExamples(d.files);
      })
      .catch(() => {});

    fetch('/api/docs')
      .then((r) => r.json())
      .then((d) => {
        if (active && Array.isArray(d.files)) setDocs(d.files);
      })
      .catch(() => {});

    return () => {
      active = false;
    };
  }, []);

  async function runQuickVerify() {
    setVerifying(true);
    try {
      const r = await fetch('/api/verify', { method: 'POST' });
      const d = await r.json();
      if (r.ok) setVerifyResult(d);
    } finally {
      setVerifying(false);
    }
  }

  const activeLabel = NAV_ITEMS.find((n) => n.id === section)?.label || 'Overview';

  return (
    <div className="min-h-screen flex flex-col lg:flex-row bg-slate-50 text-slate-900">
      <aside className="w-full lg:w-56 shrink-0 bg-white border-b lg:border-b-0 lg:border-r border-slate-200 flex flex-col">
        <div className="h-14 px-5 flex items-center border-b border-slate-200">
          <span className="text-sm font-bold tracking-tight text-slate-900">
            FlowCode Workbench
          </span>
        </div>
        <nav className="flex lg:flex-col gap-1 p-3 overflow-x-auto" aria-label="Primary navigation">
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
        <div className="hidden lg:block mt-auto p-4 border-t border-slate-200 text-xs text-slate-500 space-y-1">
          <div className="font-mono text-slate-700 truncate">FLOW-CODE</div>
          <div className="tabular-nums">
            {overview ? `${overview.wave} · ${overview.summary.supported}/${overview.summary.total}` : 'Local workspace'}
          </div>
        </div>
      </aside>

      <div className="flex-1 min-w-0 flex flex-col">
        <header className="h-14 px-6 bg-white border-b border-slate-200 flex items-center justify-between gap-4">
          <div className="flex items-center gap-2 text-xs text-slate-500">
            <span>FlowCode</span>
            <span aria-hidden="true">/</span>
            <span className="font-medium text-slate-900">{activeLabel}</span>
          </div>
          <span className="text-xs font-mono text-slate-500">Linux x86_64 · W^X</span>
        </header>

        <main className="flex-1 px-6 py-6 max-w-6xl w-full mx-auto">
          {section === 'overview' && (
            <OverviewView
              overview={overview}
              error={overviewError}
              verifyResult={verifyResult}
              verifying={verifying}
              onRunVerify={() => void runQuickVerify()}
              onNavigate={setSection}
            />
          )}
          {section === 'roadmap' && <RoadmapView roadmap={roadmap} />}
          {section === 'examples' && <ExamplesView files={examples} />}
          {section === 'docs' && <DocsView files={docs} />}
        </main>
      </div>
    </div>
  );
}
