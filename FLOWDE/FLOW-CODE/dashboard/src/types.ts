export type NavSection = 'overview' | 'benchmarks' | 'examples' | 'explorer';

export interface RepoInfoResponse {
  repo: {
    url: string;
    localPath: string;
    commitHash: string;
    commitSubject: string;
    commitDate: string;
    edition: string;
    externalDependencies: number;
  };
  toolchain: {
    rustc: string;
    cargo: string;
    llvm: string;
    host: string;
    flowcodeBinaryReady: boolean;
    flowcodeBinaryBytes: number;
  };
  counts: {
    total: number;
    src: number;
    tests: number;
    examples: number;
    benches: number;
  };
}

export interface RepoFileEntry {
  path: string;
  size: number;
  category: string;
  ext: string;
}

export interface ParsedMetric {
  group: string;
  label: string;
  medianUs: number;
  meanUs?: number;
  note?: string;
}

export interface BenchmarkResult {
  name: string;
  stdout: string;
  stderr: string;
  exitCode: number;
  durationMs: number;
  ranAt: string;
  metrics: ParsedMetric[];
  meta: Record<string, string>;
}

export interface RunExampleResult {
  command: string;
  stdout: string;
  stderr: string;
  exitCode: number;
  durationMs: number;
}
