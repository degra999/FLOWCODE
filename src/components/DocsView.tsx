import { useEffect, useState } from 'react';
import type { WorkspaceFile } from '../types';
import { formatBytes } from '../utils/flowcodeParsers';

interface DocsViewProps {
  files: WorkspaceFile[];
}

export function DocsView({ files }: DocsViewProps) {
  const [selected, setSelected] = useState(files.find((f) => f.path === 'doc/ROADMAP.md')?.path || files[0]?.path || '');
  const [content, setContent] = useState('');
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    if (!selected && files.length > 0) {
      setSelected(files.find((f) => f.path === 'doc/ROADMAP.md')?.path || files[0].path);
    }
  }, [files, selected]);

  useEffect(() => {
    if (!selected) return;
    let active = true;
    setLoading(true);
    fetch(`/api/file?path=${encodeURIComponent(selected)}`)
      .then((r) => r.json())
      .then((d) => {
        if (active) setContent(d.content || d.error || '');
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [selected]);

  return (
    <div className="space-y-4">
      <div>
        <h1 className="text-2xl font-bold tracking-tight text-slate-900">Docs & Skills</h1>
        <p className="text-sm text-slate-600 mt-1">
          Read repository specifications, <code className="font-mono text-xs text-slate-800">doc/REQUIREMENT.md</code>, <code className="font-mono text-xs text-slate-800">doc/FEATURE_MATRIX.md</code>, and <code className="font-mono text-xs text-slate-800">skill/</code> agent playbooks.
        </p>
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-12 gap-4">
        <aside className="lg:col-span-4 bg-white border border-slate-200 rounded-md overflow-hidden max-h-[620px] overflow-y-auto divide-y divide-slate-100">
          {files.map((f) => (
            <button
              key={f.path}
              type="button"
              onClick={() => setSelected(f.path)}
              className={`w-full text-left px-3 py-2 flex items-center justify-between gap-2 text-xs cursor-pointer ${
                selected === f.path
                  ? 'bg-slate-900 text-white'
                  : 'text-slate-700 hover:bg-slate-100'
              }`}
            >
              <span className="font-mono truncate">{f.path}</span>
              <span className={`tabular-nums shrink-0 ${selected === f.path ? 'text-slate-300' : 'text-slate-400'}`}>
                {formatBytes(f.size)}
              </span>
            </button>
          ))}
        </aside>
        <section className="lg:col-span-8 bg-white border border-slate-200 rounded-md overflow-hidden">
          <div className="px-4 py-2.5 border-b border-slate-200 text-xs font-mono font-medium text-slate-900">
            {selected}
          </div>
          <pre className="p-4 text-xs font-mono text-slate-800 whitespace-pre-wrap break-words max-h-[580px] overflow-y-auto bg-slate-50 leading-relaxed">
            {loading ? 'Loading document...' : content}
          </pre>
        </section>
      </div>
    </div>
  );
}
