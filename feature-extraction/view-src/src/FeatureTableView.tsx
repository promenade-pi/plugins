import { useEffect, useMemo, useState } from 'react';
import { useParams, useTheme } from './bootstrap';

/**
 * A feature table, described and previewed.
 *
 * Everything here comes from SQL against the artifact's own storage rather
 * than from a payload, because a feature table *has* no payload — it is rows,
 * and this panel is the proof of that: the same `SELECT` anyone could run in
 * the query panel or read from the notebook is what fills this screen.
 *
 * The column list comes first, not the rows. A table of 60 columns is not
 * something you read; what you need to know before using it is what is in it,
 * how much of it is actually filled, and which column is the target.
 */

interface Column {
  name: string;
  type: string;
  numeric: boolean;
  filled: number;
  min: number | null;
  max: number | null;
  mean: number | null;
  distinct: number | null;
}

const NUMERIC = /^(TINYINT|SMALLINT|INTEGER|BIGINT|HUGEINT|UTINYINT|USMALLINT|UINTEGER|UBIGINT|FLOAT|DOUBLE|DECIMAL|REAL)/i;

function quote(name: string): string {
  return `"${name.replace(/"/g, '""')}"`;
}

/**
 * A cell as text.
 *
 * Timestamps need the column's declared type to be readable: Arrow hands them
 * to JavaScript as epoch milliseconds, and a date printed as "1.3B" is a
 * number nobody can check against the log it came from.
 */
function cell(value: unknown, type: string): string {
  if (value === null || value === undefined) return '—';
  if (/^(TIMESTAMP|DATE)/i.test(type)) {
    const ms = typeof value === 'bigint' ? Number(value) : Number(value);
    const at = new Date(ms);
    return Number.isFinite(ms) && !Number.isNaN(at.getTime())
      ? at.toISOString().replace('T', ' ').slice(0, 19)
      : String(value);
  }
  if (typeof value === 'bigint') return String(value);
  return typeof value === 'number' ? compact(value) : String(value);
}

function compact(n: number): string {
  if (!Number.isFinite(n)) return '—';
  if (Math.abs(n) >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (Math.abs(n) >= 10_000) return `${Math.round(n / 1000)}K`;
  if (Number.isInteger(n)) return String(n);
  if (Math.abs(n) >= 100) return n.toFixed(0);
  if (Math.abs(n) >= 1) return n.toFixed(2);
  return n.toPrecision(2);
}

/** A row of `promenade.sql()`'s columnar result. */
function rowsOf(result: { numRows: number; columns: Record<string, unknown> }): Record<string, any>[] {
  const names = Object.keys(result.columns);
  const out: Record<string, any>[] = [];
  for (let i = 0; i < result.numRows; i++) {
    const row: Record<string, any> = {};
    for (const name of names) row[name] = (result.columns as any)[name][i];
    out.push(row);
  }
  return out;
}

const PREVIEW_ROWS = 25;
/** Describing a column costs three aggregates; a table of 400 would be one very wide query. */
const MAX_DESCRIBED = 250;

export function FeatureTableView() {
  const theme = useTheme();
  const { order } = useParams({ order: 'declared' });
  const [state, setState] = useState<{
    kind: 'loading' | 'ready' | 'error';
    message?: string;
    rows?: number;
    columns?: Column[];
    preview?: Record<string, any>[];
    table?: string;
  }>({ kind: 'loading' });

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const artifact = promenade.artifact();
        const table = artifact?.tables?.features;
        if (!table) throw new Error('This artifact has no "features" relation.');

        const described = rowsOf(await promenade.sql(`DESCRIBE ${table}`));
        const total = Number(rowsOf(await promenade.sql(`SELECT COUNT(*) AS n FROM ${table}`))[0].n);

        const kept = described.slice(0, MAX_DESCRIBED);
        // One pass for every column's statistics. Three aggregates each is a
        // wide query and a single scan, which is the right trade against 250
        // round trips.
        const parts: string[] = [];
        kept.forEach((c, i) => {
          const name = quote(String(c.column_name));
          const numeric = NUMERIC.test(String(c.column_type));
          parts.push(`COUNT(${name}) AS f${i}`);
          if (numeric) {
            parts.push(`MIN(${name}) AS lo${i}`, `MAX(${name}) AS hi${i}`, `AVG(${name}) AS av${i}`);
          } else {
            parts.push(`COUNT(DISTINCT ${name}) AS d${i}`);
          }
        });
        const stats = parts.length
          ? rowsOf(await promenade.sql(`SELECT ${parts.join(', ')} FROM ${table}`))[0]
          : {};

        const preview = rowsOf(await promenade.sql(`SELECT * FROM ${table} LIMIT ${PREVIEW_ROWS}`));

        const columns: Column[] = kept.map((c, i) => {
          const numeric = NUMERIC.test(String(c.column_type));
          const number = (v: unknown) => (v === null || v === undefined ? null : Number(v));
          return {
            name: String(c.column_name),
            type: String(c.column_type),
            numeric,
            filled: Number(stats[`f${i}`] ?? 0),
            min: numeric ? number(stats[`lo${i}`]) : null,
            max: numeric ? number(stats[`hi${i}`]) : null,
            mean: numeric ? number(stats[`av${i}`]) : null,
            distinct: numeric ? null : number(stats[`d${i}`]),
          };
        });

        if (!cancelled) setState({ kind: 'ready', rows: total, columns, preview, table });
      } catch (e: any) {
        if (!cancelled) setState({ kind: 'error', message: String(e?.message ?? e) });
      }
    })();
    return () => { cancelled = true; };
  }, []);

  const text = theme.text ?? '#1c2027';
  const dim = theme['text-dim'] ?? '#6b7280';
  const border = theme.border ?? '#dfe3ea';
  const soft = theme['bg-soft'] ?? '#f7f8fa';
  const accent = theme.accent ?? '#3b6ef5';

  const ordered = useMemo(() => {
    const columns = state.columns ?? [];
    if (order === 'filled') return [...columns].sort((l, r) => r.filled - l.filled);
    if (order === 'name') return [...columns].sort((l, r) => l.name.localeCompare(r.name));
    return columns;
  }, [state.columns, order]);

  const shell = (children: React.ReactNode) => (
    <div style={{
      width: '100%', height: '100%', overflow: 'auto', background: theme.bg ?? '#fff', color: text,
      font: '13px -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif',
    }}>{children}</div>
  );

  if (state.kind === 'loading') return shell(<div style={{ padding: 24, color: dim }}>Reading the table…</div>);
  if (state.kind === 'error') {
    return shell(
      <div style={{ padding: 24 }}>
        <div style={{ fontWeight: 600, marginBottom: 6 }}>This table could not be read</div>
        <div style={{ color: dim, lineHeight: 1.5 }}>{state.message}</div>
      </div>
    );
  }

  const rows = state.rows ?? 0;
  const types = new Map((state.columns ?? []).map((c) => [c.name, c.type]));
  const targets = ordered.filter((c) => c.name.startsWith('target_'));
  const hidden = (state.columns?.length ?? 0) < (state.preview?.length ? Object.keys(state.preview[0] ?? {}).length : 0);

  return shell(
    <>
      <div style={{ borderBottom: `1px solid ${border}`, padding: '12px 16px' }}>
        <div style={{ display: 'flex', alignItems: 'baseline', gap: 10, flexWrap: 'wrap' }}>
          <strong style={{ fontSize: 15 }}>
            {compact(rows)} rows × {ordered.length} columns
          </strong>
          {targets.length > 0 && (
            <span style={{ color: accent }}>
              target: {targets.map((t) => t.name.replace(/^target_/, '')).join(', ')}
            </span>
          )}
        </div>
        <div style={{ color: dim, fontSize: 11, marginTop: 3 }}>
          A real table: every column below is queryable from the SQL panel and readable from the
          Python notebook.{hidden && ' Only the first columns are described.'}
        </div>
      </div>

      <table style={{ width: '100%', borderCollapse: 'collapse', fontSize: 12.5 }}>
        <thead>
          <tr style={{ color: dim, fontSize: 10.5, textTransform: 'uppercase', letterSpacing: '.05em' }}>
            <th style={{ textAlign: 'left', padding: '8px 6px 6px 16px', fontWeight: 600 }}>Column</th>
            <th style={{ textAlign: 'left', padding: '8px 6px 6px', fontWeight: 600, width: 90 }}>Type</th>
            <th style={{ textAlign: 'right', padding: '8px 6px 6px', fontWeight: 600, width: 80 }}>Filled</th>
            <th style={{ textAlign: 'left', padding: '8px 16px 6px 10px', fontWeight: 600, width: 200 }}>Values</th>
          </tr>
        </thead>
        <tbody>
          {ordered.map((column, i) => {
            const share = rows > 0 ? column.filled / rows : 0;
            const isTarget = column.name.startsWith('target_');
            return (
              <tr key={column.name} style={{
                borderTop: `1px solid ${border}`,
                background: i % 2 ? soft : 'transparent',
              }}>
                <td style={{
                  padding: '6px 6px 6px 16px',
                  fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace', fontSize: 11.5,
                  color: isTarget ? accent : text,
                }}>
                  {column.name}
                </td>
                <td style={{ padding: '6px', color: dim, fontSize: 11 }}>{column.type}</td>
                <td style={{ padding: '6px', textAlign: 'right', fontVariantNumeric: 'tabular-nums', color: share < 1 ? dim : text }}>
                  {rows > 0 ? `${(share * 100).toFixed(share < 0.995 && share > 0 ? 1 : 0)}%` : '—'}
                </td>
                <td style={{ padding: '6px 16px 6px 10px', color: dim, fontSize: 11.5 }}>
                  {column.numeric
                    ? column.filled === 0
                      ? 'no values'
                      : `${compact(column.min ?? 0)} … ${compact(column.max ?? 0)} · mean ${compact(column.mean ?? 0)}`
                    : `${compact(column.distinct ?? 0)} distinct`}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>

      {(state.preview?.length ?? 0) > 0 && (
        <div style={{ padding: '14px 0 20px' }}>
          <div style={{
            color: dim, fontSize: 10.5, textTransform: 'uppercase', letterSpacing: '.05em',
            padding: '0 16px 6px',
          }}>
            First {state.preview!.length} rows
          </div>
          <div style={{ overflowX: 'auto' }}>
            <table style={{ borderCollapse: 'collapse', fontSize: 11.5, minWidth: '100%' }}>
              <thead>
                <tr>
                  {Object.keys(state.preview![0]).map((name) => (
                    <th key={name} style={{
                      textAlign: 'left', padding: '5px 10px', color: dim, fontWeight: 600,
                      whiteSpace: 'nowrap', borderBottom: `1px solid ${border}`,
                      fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace', fontSize: 10.5,
                    }}>{name}</th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {state.preview!.map((row, i) => (
                  <tr key={i} style={{ background: i % 2 ? soft : 'transparent' }}>
                    {Object.keys(state.preview![0]).map((name) => {
                      const value = row[name];
                      return (
                        <td key={name} style={{
                          padding: '4px 10px', whiteSpace: 'nowrap',
                          fontVariantNumeric: 'tabular-nums',
                          color: value === null || value === undefined ? dim : text,
                        }}>
                          {cell(value, types.get(name) ?? '')}
                        </td>
                      );
                    })}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      )}
    </>
  );
}
