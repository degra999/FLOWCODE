import { useMemo, useState } from 'react';
import { Search } from 'lucide-react';
import type { RoadmapResponse } from '../types';

interface RoadmapViewProps {
  roadmap: RoadmapResponse | null;
}

const BATCHES = ['ALL', 'B4', 'B6', 'B7', 'B8'] as const;

export function RoadmapView({ roadmap }: RoadmapViewProps) {
  const [batch, setBatch] = useState<(typeof BATCHES)[number]>('ALL');
  const [query, setQuery] = useState('');

  const filtered = useMemo(() => {
    if (!roadmap) return [];
    const q = query.trim().toLowerCase();
    return roadmap.deferred.filter((item) => {
      if (batch !== 'ALL' && item.batch !== batch) return false;
      if (!q) return true;
      return item.id.includes(q) || item.description.toLowerCase().includes(q);
    });
  }, [roadmap, batch, query]);

  if (!roadmap) {
    return <div className="text-sm text-slate-500">Loading roadmap...</div>;
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-bold tracking-tight text-slate-900">Open Roadmap</h1>
        <p className="text-sm text-slate-600 mt-1">
          Live view of <code className="font-mono text-xs text-slate-800">doc/ROADMAP.md</code> — {roadmap.summary.supported} supported, {roadmap.summary.partial} partial, {roadmap.summary.deferred} deferred remaining.
        </p>
      </div>

      <section className="bg-white border border-slate-200 rounded-md overflow-hidden">
        <div className="px-4 py-3 border-b border-slate-200">
          <h2 className="text-sm font-semibold text-slate-900">
            Open Phase Milestones ({roadmap.openPhases.length})
          </h2>
        </div>
        <ul className="divide-y divide-slate-100">
          {roadmap.openPhases.map((p) => (
            <li key={p} className="px-4 py-3 text-xs text-slate-700 leading-relaxed">
              {p}
            </li>
          ))}
        </ul>
      </section>

      <section className="bg-white border border-slate-200 rounded-md overflow-hidden">
        <div className="px-4 py-3 border-b border-slate-200 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
          <h2 className="text-sm font-semibold text-slate-900">
            Remaining Deferred Entries ({filtered.length} / {roadmap.deferred.length})
          </h2>
          <div className="flex flex-wrap items-center gap-2">
            <div className="relative">
              <Search className="w-3.5 h-3.5 text-slate-400 absolute left-2.5 top-1/2 -translate-y-1/2" />
              <input
                type="text"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Filter ID or description..."
                aria-label="Filter deferred roadmap entries"
                className="pl-8 pr-3 py-1.5 text-xs border border-slate-200 rounded-md bg-white text-slate-900 focus:outline-none focus:border-slate-400"
              />
            </div>
            <div className="flex items-center gap-1" role="group" aria-label="Filter by batch">
              {BATCHES.map((b) => (
                <button
                  key={b}
                  type="button"
                  onClick={() => setBatch(b)}
                  className={`px-2.5 py-1 text-xs font-medium rounded-md cursor-pointer ${
                    batch === b
                      ? 'bg-slate-900 text-white'
                      : 'bg-slate-100 text-slate-700 hover:bg-slate-200'
                  }`}
                >
                  {b}
                </button>
              ))}
            </div>
          </div>
        </div>
        <div className="overflow-x-auto">
          <table className="w-full text-left text-xs">
            <thead className="bg-slate-50 border-b border-slate-200 text-slate-500">
              <tr>
                <th className="px-4 py-2 font-medium w-20">ID</th>
                <th className="px-4 py-2 font-medium w-20">Batch</th>
                <th className="px-4 py-2 font-medium">Description</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-slate-100">
              {filtered.map((item) => (
                <tr key={item.id}>
                  <td className="px-4 py-2 font-mono font-semibold text-slate-900">#{item.id}</td>
                  <td className="px-4 py-2 font-mono text-slate-600">{item.batch}</td>
                  <td className="px-4 py-2 text-slate-700">{item.description}</td>
                </tr>
              ))}
              {filtered.length === 0 && (
                <tr>
                  <td colSpan={3} className="px-4 py-6 text-center text-slate-500">
                    No deferred entries match the current filter.
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      </section>
    </div>
  );
}
