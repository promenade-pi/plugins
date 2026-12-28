/** The payload `run.promenade.trace-clustering.cluster` produces. */

export interface Trait {
  feature: string;
  kind: string;
  inCluster: number;
  inLog: number;
  lift: number;
}

export interface Cluster {
  id: number;
  label: string;
  cases: number;
  share: number;
  profiles: number;
  silhouette: number;
  events: number;
  durationSecs: number | null;
  medoid: string[];
  medoidCases: number;
  distinguishing: Trait[];
  caseIds: number[];
}

export interface TreeNode {
  id: number;
  left: number | null;
  right: number | null;
  height: number;
  cases: number;
  cluster: number | null;
}

export interface Dendrogram {
  nodes: TreeNode[];
  root: number | null;
  cutHeight: number;
  truncated: boolean;
}

export interface QualityPoint {
  k: number;
  silhouette: number;
}

export interface Stats {
  traces: number;
  events: number;
  activities: number;
  profiles: number;
  clustered: number;
  assigned: number;
  clusters: number;
  chosenBy: string;
  silhouette: number;
  metric: string;
  linkage: string;
  perspectives: string[];
  dimensions: number;
}

export interface TraceClustering {
  clusters: Cluster[];
  dendrogram: Dendrogram;
  quality: QualityPoint[];
  stats: Stats;
}

export function looksLikeClustering(v: any): boolean {
  return !!v && Array.isArray(v.clusters) && !!v.stats && Array.isArray(v.quality);
}

/** A stable colour per cluster, so the tree and the list agree. */
export function clusterColour(id: number, theme: Record<string, string>): string {
  const palette = [
    theme.accent ?? '#3b6ef5',
    theme.ok ?? '#1f9d55',
    theme.warn ?? '#d18616',
    theme.danger ?? '#d64545',
    theme.experimental ?? '#8a5cf6',
    '#0e9ba8',
    '#b3568b',
    '#6b7a3a',
  ];
  return palette[id % palette.length];
}

export function compact(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 10_000) return `${Math.round(n / 1000)}K`;
  if (n >= 1_000) return `${(n / 1000).toFixed(1)}K`;
  return String(n);
}

export function duration(secs: number | null | undefined): string | null {
  if (secs == null || !Number.isFinite(secs)) return null;
  if (secs < 90) return `${secs.toFixed(0)}s`;
  const minutes = secs / 60;
  if (minutes < 90) return `${minutes.toFixed(0)} min`;
  const hours = minutes / 60;
  if (hours < 48) return `${hours.toFixed(1)} h`;
  const days = hours / 24;
  if (days < 60) return `${days.toFixed(1)} days`;
  return `${(days / 30.44).toFixed(1)} months`;
}
