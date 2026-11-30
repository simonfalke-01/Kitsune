'use client';

import { Avatar, Link } from '@/components/ui';
import { cx } from '@/components/ui/styles';
import type { ScoreboardRow } from '@/lib/api/client';
import {
  competitorAvatarTone,
  competitorProfileHref,
  parseCompetitorKind
} from '@/lib/competitors';

export const podiumRankClasses: Readonly<Record<number, string>> = {
  1: 'text-podium-first',
  2: 'text-podium-second',
  3: 'text-podium-third'
};

/** Rows within `radius` places of the competitor, clamped to the board edges. */
export function standingsWindow(
  rows: readonly ScoreboardRow[],
  selfId: string | null,
  size = 7
): ScoreboardRow[] {
  const ranked = [...rows].sort((left, right) => left.rank - right.rank);
  const selfIndex = selfId ? ranked.findIndex((row) => row.competitor_id === selfId) : -1;

  if (selfIndex < 0) {
    return ranked.slice(0, size);
  }

  const start = Math.min(Math.max(0, selfIndex - Math.floor(size / 2)), ranked.length - size);
  return ranked.slice(Math.max(0, start), Math.max(0, start) + size);
}

const seriesKeyClasses = [
  'stroke-chart-series-1',
  'stroke-chart-series-2',
  'stroke-chart-series-3',
  'stroke-chart-series-4',
  'stroke-chart-series-5',
  'stroke-chart-series-6'
] as const;

export interface StandingsSeriesKey {
  lineStyle?: 'dashed' | 'dotted' | 'solid';
  tone: number;
}

/** A short line sample that ties a ledger row to its chart series without a separate legend. */
function SeriesKey({ series }: { series: StandingsSeriesKey | undefined }) {
  return (
    <svg aria-hidden className="h-2 w-4 shrink-0" viewBox="0 0 16 8">
      {series ? (
        <line
          className={seriesKeyClasses[series.tone % seriesKeyClasses.length]}
          strokeDasharray={
            series.lineStyle === 'dashed'
              ? '4 3'
              : series.lineStyle === 'dotted'
                ? '1 3'
                : undefined
          }
          strokeLinecap="round"
          strokeWidth={2}
          x1={1}
          x2={15}
          y1={4}
          y2={4}
        />
      ) : null}
    </svg>
  );
}

interface StandingsLedgerProps {
  'aria-label': string;
  rows: readonly ScoreboardRow[];
  selfId: string | null;
  seriesById?: ReadonlyMap<string, StandingsSeriesKey>;
}

/** Rank, identity, and score in the challenge-solve row anatomy. The current competitor keeps its true position. */
export function StandingsLedger({ rows, selfId, seriesById, ...props }: StandingsLedgerProps) {
  return (
    <ol aria-label={props['aria-label']} className="m-0 grid list-none gap-0 p-0">
      {rows.map((row) => {
        const isSelf = row.competitor_id === selfId;
        const kind = parseCompetitorKind(row.competitor_kind);

        return (
          <li
            aria-current={isSelf ? 'true' : undefined}
            className={cx(
              'flex min-h-12 items-center gap-3 border-l-2 px-3 py-2',
              isSelf ? 'border-accent bg-accent-subtle' : 'border-transparent'
            )}
            key={row.competitor_id}
          >
            <span
              className={cx(
                'kitsune-optical-center w-8 shrink-0 text-right text-sm font-semibold tabular-nums',
                isSelf ? 'text-accent-text' : (podiumRankClasses[row.rank] ?? 'text-text-muted')
              )}
            >
              {row.rank}
            </span>
            <Avatar
              isDecorative
              name={row.name}
              size="small"
              tone={competitorAvatarTone(row.competitor_id)}
            />
            <span className="kitsune-optical-center min-w-0 flex-1 truncate text-sm font-medium">
              {kind ? (
                <Link href={competitorProfileHref(kind, row.competitor_id)} tone="plain">
                  {row.name}
                </Link>
              ) : (
                row.name
              )}
            </span>
            {seriesById ? <SeriesKey series={seriesById.get(row.competitor_id)} /> : null}
            <span className="kitsune-optical-center shrink-0 text-right text-sm tabular-nums text-text-muted">
              {row.score.toLocaleString()}
            </span>
          </li>
        );
      })}
    </ol>
  );
}
