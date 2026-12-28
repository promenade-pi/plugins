import { useEffect, useMemo, useState } from 'react';
import { useParams, useTheme } from './bootstrap';
import { clusterColour, compact, type TraceClustering, type TreeNode } from './types';

/**
 * The merge tree, from the top.
 *
 * What it is for: seeing *why* a number of clusters was a reasonable place to
 * stop. A cut that leaves a lot of vertical space before the next merge is one
 * the data supports; a cut through a dense ladder of merges at almost the same
 * height is one that split something arbitrary, and no summary number shows
 * that as directly as the picture does.
 *
 * Only the top of the tree is drawn. A log of thousands of profiles has
 * thousands of merges and a picture of all of them is a black band, so each
 * branch below the shown merges is one leaf saying how many cases hang off it
 * — the payload says it was truncated and so does the panel.
 */

function useViewport() {
  const [size, setSize] = useState({ w: window.innerWidth, h: window.innerHeight });
  useEffect(() => {
    const onResize = () => setSize({ w: window.innerWidth, h: window.innerHeight });
    window.addEventListener('resize', onResize);
    try { promenade.on('resize', () => onResize()); } catch { /* host not listening */ }
    return () => window.removeEventListener('resize', onResize);
  }, []);
  return size;
}

const ROW = 15;
const LEFT = 116;
const RIGHT = 18;
const TOP = 12;
const AXIS = 30;

export function TreeView({ payload }: { payload: TraceClustering }) {
  const theme = useTheme();
  const { scale } = useParams({ scale: 'linear' });
  const viewport = useViewport();
  const text = theme.text ?? '#1c2027';
  const dim = theme['text-dim'] ?? '#6b7280';
  const border = theme.border ?? '#dfe3ea';

  const layout = useMemo(() => {
    const { nodes, root } = payload.dendrogram;
    const byId = new Map<number, TreeNode>(nodes.map((n) => [n.id, n]));
    if (root == null || !byId.has(root)) return null;

    // Heights, ranked when asked for: one giant last merge otherwise squashes
    // every decision the reader is actually looking at into the left margin.
    const heights = [...new Set(nodes.map((n) => n.height))].sort((a, b) => a - b);
    const rank = new Map(heights.map((h, i) => [h, i]));
    const top = scale === 'rank' ? Math.max(1, heights.length - 1) : Math.max(1e-9, byId.get(root)!.height);
    const project = (h: number) => (scale === 'rank' ? (rank.get(h) ?? 0) / top : h / top);

    const order: number[] = [];
    const y = new Map<number, number>();
    const place = (id: number): number => {
      const node = byId.get(id);
      if (!node || node.left == null || node.right == null || !byId.has(node.left) || !byId.has(node.right)) {
        const at = order.length;
        order.push(id);
        y.set(id, at);
        return at;
      }
      const a = place(node.left);
      const b = place(node.right);
      const middle = (a + b) / 2;
      y.set(id, middle);
      return middle;
    };
    place(root);
    return { byId, y, project, leaves: order, root };
  }, [payload, scale]);

  if (!layout) {
    return (
      <div style={{ padding: 24, color: dim, background: theme.bg ?? '#fff', height: '100%' }}>
        This clustering has no merge tree: with a single profile there is nothing to join.
      </div>
    );
  }

  const { byId, y, project, leaves, root } = layout;
  const width = Math.max(320, viewport.w);
  const plot = width - LEFT - RIGHT;
  const height = Math.max(viewport.h - AXIS - TOP, leaves.length * ROW + TOP);
  const rowHeight = leaves.length > 1 ? Math.min(ROW, (height - TOP * 2) / (leaves.length - 1)) : 0;
  const px = (h: number) => LEFT + project(h) * plot;
  const py = (slot: number) => TOP + slot * rowHeight;
  const colourOf = (node: TreeNode) =>
    node.cluster == null ? dim : clusterColour(node.cluster, theme);

  const edges: React.ReactElement[] = [];
  for (const node of byId.values()) {
    if (node.left == null || node.right == null) continue;
    const left = byId.get(node.left);
    const right = byId.get(node.right);
    if (!left || !right) continue;
    const x = px(node.height);
    for (const child of [left, right]) {
      edges.push(
        <path
          key={`${node.id}-${child.id}`}
          d={`M${px(child.height)},${py(y.get(child.id)!)} H${x}`}
          stroke={colourOf(child)}
          strokeWidth={1.2}
          fill="none"
        />
      );
    }
    edges.push(
      <path
        key={`${node.id}-v`}
        d={`M${x},${py(y.get(left.id)!)} V${py(y.get(right.id)!)}`}
        stroke={colourOf(node)}
        strokeWidth={1.2}
        fill="none"
      />
    );
  }

  const cut = px(payload.dendrogram.cutHeight);

  return (
    <div style={{
      width: '100%', height: '100%', overflow: 'auto', background: theme.bg ?? '#fff', color: text,
      font: '12px -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif',
    }}>
      <svg width={width} height={height + AXIS}>
        <line x1={cut} y1={2} x2={cut} y2={height} stroke={theme.danger ?? '#d64545'}
              strokeWidth={1} strokeDasharray="3 3" />
        <text x={cut + 4} y={height + 12} fontSize={10} fill={theme.danger ?? '#d64545'}>
          cut · {payload.stats.clusters} clusters
        </text>
        {edges}
        {leaves.map((id) => {
          const node = byId.get(id)!;
          const slot = y.get(id)!;
          return (
            <g key={id}>
              <circle cx={px(node.height)} cy={py(slot)} r={2} fill={colourOf(node)} />
              <text x={LEFT - 8} y={py(slot) + 3.5} fontSize={10} textAnchor="end" fill={dim}>
                {compact(node.cases)} case{node.cases === 1 ? '' : 's'}
              </text>
              <title>{`${node.cases} cases`}</title>
            </g>
          );
        })}
        <line x1={LEFT} y1={height + 1} x2={LEFT + plot} y2={height + 1} stroke={border} />
        <text x={LEFT} y={height + 24} fontSize={10} fill={dim}>
          {scale === 'rank' ? 'merges, in order' : 'distance at which the merge happened'}
        </text>
        <text x={LEFT + plot} y={height + 24} fontSize={10} fill={dim} textAnchor="end">
          {payload.dendrogram.truncated
            ? `top ${byId.size - leaves.length} merges of ${compact(payload.stats.clustered - 1)}`
            : `${byId.size - leaves.length} merges`}
          {' · '}{byId.get(root)!.height.toFixed(3)}
        </text>
      </svg>
    </div>
  );
}
