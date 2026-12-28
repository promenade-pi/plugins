import { useMemo, useState } from 'react';
import { useParams, useTheme } from './bootstrap';
import {
  clusterColour, compact, duration,
  type Cluster, type TraceClustering,
} from './types';

/**
 * A clustering is only useful if you can act on it, so this panel is a list of
 * clusters with a button that turns each one into a log.
 *
 * Everything else here exists to answer "should I believe this?": the
 * silhouette curve, because the number of clusters is a guess until something
 * scores it; the representative case, because a cluster you cannot picture is
 * a number; and what each cluster does that the log does not, because that is
 * the sentence a reader actually takes away.
 */

function percent(value: number): string {
  if (value >= 0.9995) return '100%';
  if (value < 0.001) return '0%';
  return `${(value * 100).toFixed(1)}%`;
}

/** The silhouette against the number of clusters, and where the cut is. */
function QualityCurve({ payload, theme }: { payload: TraceClustering; theme: Record<string, string> }) {
  const dim = theme['text-dim'] ?? '#6b7280';
  const accent = theme.accent ?? '#3b6ef5';
  const points = payload.quality;
  if (points.length < 2) return null;

  const width = 260;
  const height = 46;
  const lo = Math.min(0, ...points.map((p) => p.silhouette));
  const hi = Math.max(0.001, ...points.map((p) => p.silhouette));
  const x = (i: number) => (i / (points.length - 1)) * (width - 8) + 4;
  const y = (v: number) => height - 6 - ((v - lo) / (hi - lo)) * (height - 14);
  const path = points.map((p, i) => `${i ? 'L' : 'M'}${x(i).toFixed(1)},${y(p.silhouette).toFixed(1)}`).join('');
  const at = points.findIndex((p) => p.k === payload.stats.clusters);

  return (
    <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
      <svg width={width} height={height} style={{ overflow: 'visible' }}>
        <path d={path} fill="none" stroke={dim} strokeWidth={1.25} />
        {points.map((p, i) => (
          <circle key={p.k} cx={x(i)} cy={y(p.silhouette)} r={i === at ? 3.5 : 1.8}
                  fill={i === at ? accent : dim}>
            <title>{`${p.k} clusters · silhouette ${p.silhouette.toFixed(3)}`}</title>
          </circle>
        ))}
        {at >= 0 && (
          <line x1={x(at)} y1={y(points[at].silhouette) + 5} x2={x(at)} y2={height}
                stroke={accent} strokeWidth={1} strokeDasharray="2 2" />
        )}
        <text x={4} y={height + 10} fontSize={9} fill={dim}>{points[0].k}</text>
        <text x={width - 8} y={height + 10} fontSize={9} fill={dim} textAnchor="end">
          {points[points.length - 1].k}
        </text>
      </svg>
      <div style={{ color: dim, fontSize: 11, maxWidth: 230, lineHeight: 1.45 }}>
        How well cases sit in their own cluster, at each number of clusters.
        {' '}
        {payload.stats.chosenBy === 'silhouette'
          ? `${payload.stats.clusters} scored best.`
          : `You asked for ${payload.stats.clusters}.`}
      </div>
    </div>
  );
}

function Extract({ cluster, theme }: { cluster: Cluster; theme: Record<string, string> }) {
  const [state, setState] = useState<{ kind: 'idle' | 'busy' | 'done' | 'error'; message?: string }>({ kind: 'idle' });
  const border = theme.border ?? '#dfe3ea';
  const accent = theme.accent ?? '#3b6ef5';

  const run = async () => {
    setState({ kind: 'busy' });
    try {
      const result = await promenade.deriveLog(
        [{ kind: 'keepCases', traces: cluster.caseIds, label: cluster.label }],
        { group: `cluster:${cluster.id}`, name: `${cluster.label} · ${compact(cluster.cases)} cases` },
      );
      setState({ kind: 'done', message: result.name });
    } catch (e: any) {
      setState({ kind: 'error', message: String(e?.message ?? e) });
    }
  };

  if (state.kind === 'done') {
    return (
      <span style={{ fontSize: 11, color: theme.ok ?? '#1f9d55' }} title={state.message}>
        ✓ log created
      </span>
    );
  }
  return (
    <>
      <button
        onClick={run}
        disabled={state.kind === 'busy'}
        title="Creates a log containing only this cluster's cases. It is a view over the same data, not a copy."
        style={{
          padding: '3px 10px', fontSize: 11, borderRadius: 6, cursor: 'pointer',
          border: `1px solid ${border}`, background: 'transparent', color: accent,
        }}
      >
        {state.kind === 'busy' ? 'Creating…' : 'Extract as a log'}
      </button>
      {state.kind === 'error' && (
        <span style={{ fontSize: 11, color: theme.danger ?? '#d64545' }}>{state.message}</span>
      )}
    </>
  );
}

export function ClustersView({ payload }: { payload: TraceClustering }) {
  const theme = useTheme();
  const { order } = useParams({ order: 'size' });
  const text = theme.text ?? '#1c2027';
  const dim = theme['text-dim'] ?? '#6b7280';
  const border = theme.border ?? '#dfe3ea';
  const soft = theme['bg-soft'] ?? '#f7f8fa';
  const stats = payload.stats;

  const clusters = useMemo(() => {
    const list = [...payload.clusters];
    if (order === 'silhouette') return list.sort((l, r) => r.silhouette - l.silhouette);
    if (order === 'duration') {
      return list.sort((l, r) => (r.durationSecs ?? -1) - (l.durationSecs ?? -1));
    }
    return list.sort((l, r) => r.cases - l.cases);
  }, [payload, order]);

  const biggest = Math.max(1, ...payload.clusters.map((c) => c.cases));

  return (
    <div style={{
      width: '100%', height: '100%', overflow: 'auto', background: theme.bg ?? '#fff', color: text,
      font: '13px -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif',
    }}>
      <div style={{ borderBottom: `1px solid ${border}`, padding: '12px 16px 14px' }}>
        <div style={{ display: 'flex', alignItems: 'baseline', gap: 10, flexWrap: 'wrap' }}>
          <strong style={{ fontSize: 15 }}>{stats.clusters} clusters</strong>
          <span style={{ color: dim }}>
            over {compact(stats.traces)} cases · silhouette {stats.silhouette.toFixed(3)}
          </span>
        </div>
        <div style={{ color: dim, fontSize: 11, marginTop: 3 }}>
          {stats.perspectives.join(' + ')} · {stats.metric} distance · {stats.linkage} linkage
          {' · '}{compact(stats.profiles)} distinct profiles over {stats.dimensions} features
          {stats.assigned > 0 && ` · ${compact(stats.assigned)} cases joined their nearest cluster after the tree was built`}
        </div>
        <div style={{ marginTop: 10 }}>
          <QualityCurve payload={payload} theme={theme} />
        </div>
      </div>

      {clusters.length === 0 ? (
        <div style={{ padding: 24, color: dim }}>
          Nothing to cluster: this log has no case with an activity in it.
        </div>
      ) : clusters.map((cluster) => {
        const colour = clusterColour(cluster.id, theme);
        const spent = duration(cluster.durationSecs);
        return (
          <div key={cluster.id} style={{ borderBottom: `1px solid ${border}`, padding: '12px 16px' }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
              <span style={{ width: 9, height: 9, borderRadius: 5, background: colour, flex: '0 0 auto' }} />
              <strong>{cluster.label}</strong>
              <span style={{ color: dim, fontVariantNumeric: 'tabular-nums' }}>
                {compact(cluster.cases)} cases · {percent(cluster.share)}
              </span>
              <span style={{ color: dim, fontSize: 11 }}>
                {cluster.events.toFixed(1)} events{spent && ` · ${spent}`}
                {' · '}silhouette {cluster.silhouette.toFixed(2)}
              </span>
              <span style={{ flex: '1 1 auto' }} />
              <Extract cluster={cluster} theme={theme} />
            </div>

            <div style={{ height: 4, background: soft, borderRadius: 3, margin: '8px 0 10px' }}>
              <div style={{
                width: `${(cluster.cases / biggest) * 100}%`, height: '100%',
                background: colour, borderRadius: 3, opacity: 0.75,
              }} />
            </div>

            {cluster.distinguishing.length > 0 && (
              <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', marginBottom: 8 }}>
                {cluster.distinguishing.map((t) => {
                  const up = t.lift > 1;
                  const tone = up ? colour : (theme['text-dim'] ?? '#6b7280');
                  // "×0.00" is a true number and a useless one. An activity
                  // this cluster simply never does is the more readable fact,
                  // and it is what a ratio that small always means.
                  const amount = t.inCluster < 0.005 ? 'never'
                    : t.lift >= 1 ? `×${t.lift.toFixed(1)}`
                    : `×${t.lift.toFixed(2)}`;
                  return (
                    <span
                      key={t.feature}
                      title={`${t.inCluster.toFixed(2)} times per case here, ${t.inLog.toFixed(2)} across the log`}
                      style={{
                        padding: '2px 8px', borderRadius: 999, fontSize: 11,
                        border: `1px solid ${tone}`, background: up ? `${colour}14` : 'transparent',
                        color: up ? text : dim,
                      }}
                    >
                      {up ? '▲' : '▼'} {t.feature}
                      <span style={{ color: dim }}> {amount}</span>
                    </span>
                  );
                })}
              </div>
            )}

            {cluster.medoid.length > 0 && (
              <div style={{ fontSize: 11.5, color: dim, lineHeight: 1.5 }}>
                <span style={{ textTransform: 'uppercase', fontSize: 10, letterSpacing: '.05em' }}>
                  Most typical case
                </span>
                {cluster.medoidCases > 1 && ` · this exact behaviour in ${compact(cluster.medoidCases)} cases`}
                <div style={{ color: text, marginTop: 3 }}>
                  {cluster.medoid.slice(0, 24).join(' → ')}
                  {cluster.medoid.length > 24 && ` → … (${cluster.medoid.length} events)`}
                </div>
              </div>
            )}
          </div>
        );
      })}
    </div>
  );
}
