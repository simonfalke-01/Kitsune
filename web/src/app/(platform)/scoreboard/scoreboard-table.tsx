'use client';

import { CircleCheck } from 'lucide-react';
import { type ReactNode, useEffect, useRef, useState } from 'react';

import { BloodBadge, bloodLabels } from '../challenges/challenge-blood-badge';
import { categoryRailClasses, challengeCategoryDefinition } from '../challenges/challenge-category';
import { podiumRankClasses } from '@/components/standings/standings-ledger';
import {
  Avatar,
  Link,
  Sparkline,
  Table,
  TableBody,
  TableCell,
  TableColumn,
  TableHeader,
  TableRow
} from '@/components/ui';
import { cx } from '@/components/ui/styles';
import type { ScoreboardRow } from '@/lib/api/client';
import {
  competitorAvatarTone,
  competitorProfileHref,
  parseCompetitorKind
} from '@/lib/competitors';
import type { ScoreboardMatrix } from '@/lib/scoreboard-matrix';
import type { ChartSeries } from '@/lib/visualization/types';

const identityWidth =
  'w-scoreboard-identity-compact min-w-scoreboard-identity-compact sm:w-scoreboard-identity sm:min-w-scoreboard-identity';

/** A solved cell: podium places keep a distinct shape as well as their colour. */
function SolveMark({ challengeName, place }: { challengeName: string; place: 1 | 2 | 3 | null }) {
  if (place) {
    return (
      <span className="inline-flex align-middle">
        <BloodBadge label={`${bloodLabels[place]} on ${challengeName}`} place={place} />
      </span>
    );
  }

  return (
    <span className="inline-flex align-middle">
      <CircleCheck aria-hidden className="size-4 text-success" />
      <span className="sr-only">{`Solved ${challengeName}`}</span>
    </span>
  );
}

interface ScoreboardTableProps {
  activeCompetitorId: string | null;
  /** Recent score path per competitor, drawn beside the score. */
  sparklineByCompetitor: ReadonlyMap<string, ChartSeries>;
  /** Pinned over the top-left corner, above the identity column. */
  corner?: ReactNode;
  emptyState: ReactNode;
  matrix: ScoreboardMatrix;
  onActiveCompetitorChange: (competitorId: string | null) => void;
  /** Called with a row's rank when it nears the visible region, so its sparkline can load. */
  onRowVisible: (rank: number) => void;
  rows: readonly ScoreboardRow[];
  selfCompetitorId: string | null;
}

/** Standings and solves in one ledger: identity and score lead, one slanted column per challenge follows. */
export function ScoreboardTable({
  activeCompetitorId,
  corner,
  emptyState,
  matrix,
  onActiveCompetitorChange,
  onRowVisible,
  rows,
  selfCompetitorId,
  sparklineByCompetitor
}: ScoreboardTableProps) {
  const onRowVisibleRef = useRef(onRowVisible);
  const [observer, setObserver] = useState<IntersectionObserver | null>(null);

  useEffect(() => {
    onRowVisibleRef.current = onRowVisible;
  }, [onRowVisible]);

  useEffect(() => {
    if (typeof IntersectionObserver === 'undefined') {
      return;
    }

    const next = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          const rank = Number((entry.target as HTMLElement).dataset.rank);

          if (entry.isIntersecting && Number.isFinite(rank)) {
            onRowVisibleRef.current(rank);
          }
        }
      },
      { rootMargin: '200px 0px' }
    );
    setObserver(next);

    return () => next.disconnect();
  }, []);

  return (
    <Table
      appearance="flush"
      aria-label="Scoreboard"
      corner={corner}
      wrapperClassName="kitsune-scroll-region max-h-workspace overflow-auto sm:max-h-none sm:min-h-chart sm:flex-1"
      wrapperLabel="Scrollable scoreboard"
    >
      <TableHeader className="sticky top-0 z-sticky-header">
        <TableColumn
          className={cx(
            'sticky left-0 z-sticky-header h-scoreboard-corner-compact bg-surface-sunken align-bottom sm:h-scoreboard-corner',
            identityWidth
          )}
          isRowHeader
        >
          <span className="flex items-baseline justify-between gap-3 sm:sr-only">
            <span>Competitor</span>
            <span>Score</span>
          </span>
        </TableColumn>
        {matrix.challenges.map((challenge) => {
          const tone = challengeCategoryDefinition(challenge.category).tone;

          return (
            <TableColumn
              className={cx(
                'h-scoreboard-corner-compact min-w-12 border-b-2 p-0 sm:h-scoreboard-corner',
                categoryRailClasses[tone]
              )}
              key={challenge.id}
            >
              <span className="relative block h-scoreboard-corner-compact w-full sm:h-scoreboard-corner">
                <span className="absolute bottom-3 left-1/2 block w-slanted-label origin-bottom-left -rotate-45 truncate text-left text-xs font-medium tracking-normal text-text-muted">
                  {challenge.name}
                </span>
                <span className="sr-only">{`, ${challenge.category}, ${challenge.points} points`}</span>
              </span>
            </TableColumn>
          );
        })}
      </TableHeader>
      <TableBody emptyState={emptyState}>
        {rows.map((row) => {
          const solved = matrix.solvedByCompetitor.get(row.competitor_id) ?? new Set<string>();
          const bloods = matrix.bloodByCompetitor.get(row.competitor_id);
          const kind = parseCompetitorKind(row.competitor_kind);
          const isSelf = row.competitor_id === selfCompetitorId;
          const isChartLinked = activeCompetitorId === row.competitor_id;
          const stickySelf = isSelf
            ? 'sticky top-scoreboard-corner-compact bottom-0 z-sticky-header bg-inherit sm:top-scoreboard-corner'
            : null;

          return (
            <TableRow
              appearance="static"
              className={cx(
                isSelf
                  ? 'bg-accent-subtle'
                  : isChartLinked
                    ? 'bg-surface-active'
                    : 'bg-surface-raised'
              )}
              id={row.competitor_id}
              key={row.competitor_id}
              onHoverEnd={() => {
                onActiveCompetitorChange(null);
              }}
              onHoverStart={() => {
                onActiveCompetitorChange(row.competitor_id);
              }}
            >
              <TableCell
                className={cx(
                  'sticky left-0 z-sticky border-l-2 bg-inherit',
                  isSelf ? 'border-accent' : 'border-transparent',
                  stickySelf,
                  identityWidth
                )}
              >
                <span className="flex min-w-0 items-center gap-3">
                  <span
                    aria-hidden
                    data-rank={row.rank}
                    ref={(node) => {
                      if (!node || !observer) {
                        return;
                      }

                      observer.observe(node);
                      return () => observer.unobserve(node);
                    }}
                  />
                  <span
                    className={cx(
                      'w-6 shrink-0 text-right font-semibold tabular-nums',
                      isSelf
                        ? 'text-accent-text'
                        : (podiumRankClasses[row.rank] ?? 'text-text-muted')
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
                  <span className="min-w-0 flex-1 truncate font-medium">
                    {kind ? (
                      <Link href={competitorProfileHref(kind, row.competitor_id)} tone="plain">
                        {row.name}
                      </Link>
                    ) : (
                      row.name
                    )}
                    {isSelf ? <span className="sr-only"> (you)</span> : null}
                  </span>
                  <span className="shrink-0 text-right font-semibold tabular-nums">
                    {row.score.toLocaleString()}
                  </span>
                  <span aria-hidden className="hidden shrink-0 sm:block">
                    {sparklineByCompetitor.get(row.competitor_id) ? (
                      <Sparkline
                        interpolation="step"
                        series={sparklineByCompetitor.get(row.competitor_id)!}
                      />
                    ) : null}
                  </span>
                </span>
              </TableCell>
              {matrix.challenges.map((challenge) => (
                <TableCell
                  className={cx('min-w-12 px-0 text-center', stickySelf)}
                  key={challenge.id}
                >
                  {solved.has(challenge.id) ? (
                    <SolveMark
                      challengeName={challenge.name}
                      place={bloods?.get(challenge.id) ?? null}
                    />
                  ) : null}
                </TableCell>
              ))}
            </TableRow>
          );
        })}
      </TableBody>
    </Table>
  );
}
