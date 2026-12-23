export type NavSection = 'overview' | 'roadmap' | 'examples' | 'docs';

export interface BinaryEntry {
  name: string;
  path: string;
  sha256: string;
  sizeBytes: number;
}

export interface FeatureSummary {
  total: number;
  supported: number;
  partial: number;
  deferred: number;
}

export interface ToolStatus {
  name: string;
  available: boolean;
  version: string;
}

export interface OverviewResponse {
  repo: string;
  wave: string;
  binaries: BinaryEntry[];
  totalBytes: number;
  summary: FeatureSummary;
  openPhaseCount: number;
  deferredCount: number;
  exampleCount: number;
  tools: ToolStatus[];
  highlights: string[];
}

export interface RoadmapDeferredItem {
  id: string;
  description: string;
  batch: 'B4' | 'B6' | 'B7' | 'B8' | 'Other';
}

export interface RoadmapResponse {
  summary: FeatureSummary;
  openPhases: string[];
  deferred: RoadmapDeferredItem[];
}

export interface WorkspaceFile {
  path: string;
  size: number;
  group: string;
}

export interface RunResult {
  command: string;
  exitCode: number;
  stdout: string;
  stderr: string;
  durationMs: number;
}

export interface VerifyCheck {
  label: string;
  exitCode: number;
  output: string;
}

export interface VerifyResponse {
  durationMs: number;
  ranAt: string;
  checks: VerifyCheck[];
}
