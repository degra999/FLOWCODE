import { useEffect, useState } from 'react';
import { Search } from 'lucide-react';
import type { RepoFileEntry } from '../types';

interface ExplorerViewProps {
  files: RepoFileEntry[];
}

const CATEGORIES = ['all', 'root', 'src', 'compiler_fc', 'benches', 'tests', 'doc', 'examples', 'scripts'];

function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  return `${(bytes / 1024).toFixed(1)} KB`;
}

export function ExplorerView({ files }: ExplorerViewProps) {
  const [category, setCategory] = useState('all');
  const [query, setQuery] = useState('');
  const [selectedPath, setSelectedPath] = useState('README.md');
  const [content, setContent] = useState('');
  const [loading, setLoading] = useState(false);

  const filtered = files.filter((f) => {
    const matchCat = category === 'all' || f.category === category;
    const matchQuery = f.path.toLowerCase().includes(query.trim().toLowerCase());
    return matchCat && matchQuery;
  });

  const activePath = filtered.some((f) => f.path === selectedPath)
    ? selectedPath
    : filtered[0]?.path || selectedPath;

  useEffect(() => {
    if (!activePath) return;
    let cancelled = false;
    setLoading(true);
    fetch(`/api/file?path=${encodeURIComponent(activePath)}`)
      .then((r) => r.json())
      .then((data) => {
        if (cancelled) return;
        setContent(data.error ? `Unable to read file: ${data.error}` : data.content || '');
      })
      .catch(() => {
        if (!cancelled) setContent('Failed to load file.');
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [activePath]);

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-semibold tracking-tight text-slate-900">Repository Explorer</h1>
        <p className="text-sm text-slate-600 mt-1">
          Read-only view of repository files, excluding ignored build output and sensitive files.
        </p>
      </div>

      <div className="flex flex-wrap items-center gap-1 p-1 bg-slate-100 rounded-md w-fit max-w-full overflow-x-auto">
        {CATEGORIES.map((cat) => (
          <button
            key={cat}
            type="button"
            onClick={() => setCategory(cat)}
            className={`px-3 py-1.5 text-xs font-medium rounded transition-colors whitespace-nowrap shrink-0 cursor-pointer ${
              category === cat ? 'bg-white text-slate-900 shadow-xs' : 'text-slate-600 hover:text-slate-900'
            }`}
          >
            {cat}
          </button>
        ))}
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
                placeholder="Search file paths..."
                className="w-full pl-8 pr-3 py-1.5 text-xs bg-slate-50 border border-slate-200 rounded-md focus:outline-none focus:ring-2 focus:ring-orange-700/20 focus:border-orange-700"
              />
            </label>
          </div>
          <div className="max-h-[600px] overflow-y-auto divide-y divide-slate-100">
            {filtered.length === 0 ? (
              <div className="p-4 text-xs text-slate-500">No files found.</div>
            ) : (
              filtered.map((f) => {
                const isSelected = f.path === activePath;
                return (
                  <button
                    key={f.path}
                    type="button"
                    onClick={() => setSelectedPath(f.path)}
                    className={`w-full text-left px-4 py-2 flex items-center justify-between gap-2 text-xs transition-colors cursor-pointer ${
                      isSelected ? 'bg-slate-900 text-white' : 'text-slate-700 hover:bg-slate-50'
                    }`}
                  >
                    <span className="font-mono truncate">{f.path}</span>
                    <span className={`font-mono tabular-nums shrink-0 ${isSelected ? 'text-slate-300' : 'text-slate-400'}`}>
                      {formatSize(f.size)}
                    </span>
                  </button>
                );
              })
            )}
          </div>
        </div>

        <div className="lg:col-span-8 border border-slate-200 bg-white rounded-lg overflow-hidden">
          <div className="px-4 py-3 border-b border-slate-200 text-xs font-mono text-slate-800 truncate">
            {activePath}
          </div>
          <pre className="p-4 bg-slate-900 text-slate-100 text-xs overflow-x-auto leading-relaxed max-h-[640px]">
            {loading ? 'Loading file...' : content}
          </pre>
        </div>
      </div>
    </div>
  );
}
