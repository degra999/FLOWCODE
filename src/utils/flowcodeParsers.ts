export interface FeatureSummary {
  total: number;
  supported: number;
  partial: number;
  deferred: number;
}

export interface RoadmapDeferredItem {
  id: string;
  description: string;
  batch: 'B4' | 'B6' | 'B7' | 'B8' | 'Other';
}

export interface BinaryEntry {
  name: string;
  path: string;
  sha256: string;
  sizeBytes: number;
}

export function classifyBatch(idStr: string): RoadmapDeferredItem['batch'] {
  const id = Number.parseInt(idStr, 10);
  if (id === 25) return 'B4';
  if ([91, 101, 131, 148, 152, 157, 158, 159, 160, 191, 192, 193, 194, 195].includes(id)) return 'B6';
  if ([162, 163, 166, 167, 168, 169, 170, 171, 172, 173, 182, 183, 184].includes(id)) return 'B7';
  if ((id >= 26 && id <= 30) || (id >= 211 && id <= 220)) return 'B8';
  return 'Other';
}

export function parseFeatureMatrixCounts(markdown: string): FeatureSummary {
  const lines = markdown.split(/\r?\n/);
  let supported = 0;
  let partial = 0;
  let deferred = 0;
  for (const line of lines) {
    if (!/^\|\s*`\d{3}`\s*\|/.test(line)) continue;
    const cols = line.split('|');
    const status = (cols[2] || '').toUpperCase();
    if (status.includes('SUPPORTED')) supported += 1;
    else if (status.includes('PARTIAL')) partial += 1;
    else if (status.includes('DEFERRED')) deferred += 1;
  }
  return { total: supported + partial + deferred, supported, partial, deferred };
}

export function parseRoadmapDeferred(markdown: string): RoadmapDeferredItem[] {
  const items: RoadmapDeferredItem[] = [];
  for (const line of markdown.split(/\r?\n/)) {
    const m = line.match(/^- \[ \] `DEFERRED` (\d{3}) — (.+)$/);
    if (m) {
      items.push({
        id: m[1],
        description: m[2].trim(),
        batch: classifyBatch(m[1]),
      });
    }
  }
  return items;
}

export function parseRoadmapOpenPhases(markdown: string): string[] {
  const items: string[] = [];
  for (const line of markdown.split(/\r?\n/)) {
    if (line.startsWith('- [ ] **')) {
      items.push(line.replace(/^- \[ \] /, '').trim());
    }
  }
  return items;
}

export function parseSha256Sums(content: string): Array<{ sha256: string; path: string; name: string }> {
  const out: Array<{ sha256: string; path: string; name: string }> = [];
  for (const line of content.split(/\r?\n/)) {
    const m = line.trim().match(/^([a-f0-9]{64})\s+(.+)$/);
    if (m) {
      const p = m[2].trim();
      const parts = p.split('/');
      out.push({ sha256: m[1], path: p, name: parts[parts.length - 1] || p });
    }
  }
  return out;
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MiB`;
}

export function isSafeRelativeSubpath(rel: string): boolean {
  if (!rel || typeof rel !== 'string') return false;
  if (rel.includes('\0') || rel.startsWith('/') || rel.startsWith('\\')) return false;
  const parts = rel.split(/[\\/]+/);
  return parts.every((p) => p.length > 0 && p !== '.' && p !== '..');
}
