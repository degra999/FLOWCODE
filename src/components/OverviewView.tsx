import { CheckCircle2, ShieldCheck, XCircle } from 'lucide-react';
import type { NavSection, OverviewResponse, VerifyResponse } from '../types';
import { formatBytes } from '../utils/flowcodeParsers';

interface OverviewViewProps {
  overview: OverviewResponse | null;
  error: string | null;
  verifyResult: VerifyResponse | null;
  verifying: boolean;
  onRunVerify: () => void;
  onNavigate: (section: NavSection) => void;
}

export function OverviewView({
  overview,
  error,
  verifyResult,
  verifying,
  onRunVerify,
  onNavigate,
}: OverviewViewProps) {
  if (error) {
    return (
      <div className="border border-red-200 bg-red-50 rounded-md p-4 text-sm text-red-800">
        {error}
      </div>
    );
  }
  if (!overview) {
    return <div className="text-sm text-slate-500">Loading toolchain state...</div>;
  }

  const pct = overview.summary.total > 0
    ? Math.round((overview.summary.supported / overview.summary.total) * 1000) / 10
    : 0;

  return (
    <div className="space-y-6">
      <div className="flex flex-col sm:flex-row sm:items-end justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold tracking-tight text-slate-900">
            FlowCode Self-Hosted Toolchain
          </h1>
          <p className="text-sm text-slate-600 mt-1">
            {overview.repo} · {overview.wave} · Static W^X Linux x86-64 ELF64
          </p>
        </div>
        <button
          type="button"
          onClick={onRunVerify}
          disabled={verifying}
          className="inline-flex items-center gap-2 px-4 py-2 text-sm font-medium rounded-md bg-slate-900 text-white hover:bg-slate-800 disabled:opacity-50 cursor-pointer shrink-0"
        >
          <ShieldCheck className="w-4 h-4" />
          {verifying ? 'Verifying...' : 'Run Quick Verification'}
        </button>
      </div>

      <div className="grid grid-cols-2 lg:grid-cols-4 gap-4">
        <div className="bg-white border border-slate-200 rounded-md p-4">
          <div className="text-xs font-medium text-slate-500">Feature Coverage</div>
          <div className="mt-1 text-2xl font-bold tabular-nums text-slate-900">
            {overview.summary.supported} / {overview.summary.total}
          </div>
          <div className="mt-1 text-xs text-slate-600 tabular-nums">{pct}% Supported</div>
        </div>
        <div className="bg-white border border-slate-200 rounded-md p-4">
          <div className="text-xs font-medium text-slate-500">Open Deferred</div>
          <div className="mt-1 text-2xl font-bold tabular-nums text-slate-900">
            {overview.deferredCount}
          </div>
          <button
            type="button"
            onClick={() => onNavigate('roadmap')}
            className="mt-1 text-xs font-medium text-orange-700 hover:underline cursor-pointer"
          >
            View {overview.openPhaseCount} open phase tasks
          </button>
        </div>
        <div className="bg-white border border-slate-200 rounded-md p-4">
          <div className="text-xs font-medium text-slate-500">Release Binaries</div>
          <div className="mt-1 text-2xl font-bold tabular-nums text-slate-900">
            {overview.binaries.length}
          </div>
          <div className="mt-1 text-xs text-slate-600 tabular-nums">
            {formatBytes(overview.totalBytes)} total
          </div>
        </div>
        <div className="bg-white border border-slate-200 rounded-md p-4">
          <div className="text-xs font-medium text-slate-500">Runnable Examples</div>
          <div className="mt-1 text-2xl font-bold tabular-nums text-slate-900">
            {overview.exampleCount}
          </div>
          <button
            type="button"
            onClick={() => onNavigate('examples')}
            className="mt-1 text-xs font-medium text-orange-700 hover:underline cursor-pointer"
          >
            Open live playground
          </button>
        </div>
      </div>

      {verifyResult && (
        <section aria-label="Live verification results" className="bg-white border border-slate-200 rounded-md overflow-hidden">
          <div className="px-4 py-3 border-b border-slate-200 flex items-center justify-between">
            <h2 className="text-sm font-semibold text-slate-900">Live Verification Results</h2>
            <span className="text-xs text-slate-500 tabular-nums">{verifyResult.durationMs} ms</span>
          </div>
          <div className="divide-y divide-slate-200">
            {verifyResult.checks.map((c) => (
              <div key={c.label} className="px-4 py-3 flex items-start gap-3">
                {c.exitCode === 0 ? (
                  <CheckCircle2 className="w-4 h-4 text-emerald-700 shrink-0 mt-0.5" />
                ) : (
                  <XCircle className="w-4 h-4 text-red-700 shrink-0 mt-0.5" />
                )}
                <div className="min-w-0 flex-1">
                  <div className="text-xs font-semibold text-slate-900">{c.label}</div>
                  <pre className="mt-1 text-xs font-mono text-slate-600 whitespace-pre-wrap break-all">
                    {c.output}
                  </pre>
                </div>
              </div>
            ))}
          </div>
        </section>
      )}

      <div className="grid grid-cols-1 lg:grid-cols-3 gap-6 items-start">
        <section className="lg:col-span-2 bg-white border border-slate-200 rounded-md overflow-hidden">
          <div className="px-4 py-3 border-b border-slate-200">
            <h2 className="text-sm font-semibold text-slate-900">
              Verified Toolchain Binaries (<code className="font-mono text-xs font-normal text-slate-600">bin/SHA256SUMS</code>)
            </h2>
          </div>
          <div className="overflow-x-auto">
            <table className="w-full text-left text-xs">
              <thead className="bg-slate-50 border-b border-slate-200 text-slate-500">
                <tr>
                  <th className="px-4 py-2 font-medium">Binary</th>
                  <th className="px-4 py-2 font-medium text-right">Size</th>
                  <th className="px-4 py-2 font-medium">SHA-256</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-slate-100">
                {overview.binaries.map((b) => (
                  <tr key={b.name}>
                    <td className="px-4 py-2.5 font-mono font-medium text-slate-900">{b.name}</td>
                    <td className="px-4 py-2.5 text-right tabular-nums text-slate-600 whitespace-nowrap">
                      {b.sizeBytes.toLocaleString()} B
                    </td>
                    <td className="px-4 py-2.5 font-mono text-slate-500 truncate max-w-[260px]" title={b.sha256}>
                      {b.sha256.slice(0, 24)}...
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </section>

        <div className="space-y-6">
          <section className="bg-white border border-slate-200 rounded-md overflow-hidden">
            <div className="px-4 py-3 border-b border-slate-200">
              <h2 className="text-sm font-semibold text-slate-900">{overview.wave} Highlights</h2>
            </div>
            <ul className="px-7 py-4 space-y-2 text-xs text-slate-700 list-disc">
              {overview.highlights.map((h) => (
                <li key={h} className="leading-relaxed">{h}</li>
              ))}
            </ul>
          </section>

          <section className="bg-white border border-slate-200 rounded-md overflow-hidden">
            <div className="px-4 py-3 border-b border-slate-200">
              <h2 className="text-sm font-semibold text-slate-900">Host Environment</h2>
            </div>
            <ul className="divide-y divide-slate-100">
              {overview.tools.map((t) => (
                <li key={t.name} className="px-4 py-2 flex items-center justify-between gap-2 text-xs">
                  <span className="font-mono text-slate-900">{t.name}</span>
                  <span className={`truncate max-w-[170px] ${t.available ? 'text-emerald-700' : 'text-amber-700'}`}>
                    {t.available ? 'Ready' : 'Missing'}
                  </span>
                </li>
              ))}
            </ul>
          </section>
        </div>
      </div>
    </div>
  );
}
