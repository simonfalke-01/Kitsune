'use client';

import { CircleCheck } from 'lucide-react';
import { type ReactNode, useEffect, useMemo, useRef, useState } from 'react';

import { BloodBadge, bloodLabels } from '../challenges/challenge-blood-badge';
import {
  categorySurfaceClasses,
  categoryTextClasses,
  challengeCategoryDefinition
} from '../challenges/challenge-category';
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

/**
 * Static class map so Tailwind emits every span cap. Challenge columns are at
 * least min-w-16 and may stretch, so a run is never narrower than its cap. A
 * lone challenge widens to min-w-24 so its category name has room.
 */
const categoryLabelCaps = [
  'max-w-24',
  'max-w-scoreboard-span-2',
  'max-w-scoreboard-span-3',
  'max-w-scoreboard-span-4',
  'max-w-scoreboard-span-5',
  'max-w-scoreboard-span-6',
  'max-w-scoreboard-span-7',
  'max-w-scoreboard-span-8'
] as const;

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
  // Challenges arrive in consecutive category runs; each run gets one label
  // spanning exactly its columns (challenge columns are a uniform min-w-16).
  const categoryRuns = useMemo(() => {
    const runs = new Map<string, { isFirst: boolean; isLast: boolean; size: number }>();
    const spans: { category: string; end: number; start: number }[] = [];

    for (let index = 0; index < matrix.challenges.length; index += 1) {
      const challenge = matrix.challenges[index];

      if (!challenge) {
        continue;
      }

      const last = spans[spans.length - 1];

      if (last && last.category === challenge.category) {
        last.end = index + 1;
      } else {
        spans.push({ category: challenge.category, end: index + 1, start: index });
      }
    }

    for (const span of spans) {
      for (let index = span.start; index < span.end; index += 1) {
        const challenge = matrix.challenges[index];

        if (challenge) {
          runs.set(challenge.id, {
            isFirst: index === span.start,
            isLast: index === span.end - 1,
            size: span.end - span.start
          });
        }
      }
    }

    return runs;
  }, [matrix.challenges]);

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
          const definition = challengeCategoryDefinition(challenge.category);
          const tone = definition.tone;
          const CategoryIcon = definition.icon;
          const run = categoryRuns.get(challenge.id);

          return (
            <TableColumn
              className={cx('align-bottom', run?.size === 1 ? 'min-w-24' : 'min-w-16')}
              inset="none"
              key={challenge.id}
            >
              <span className="flex h-scoreboard-corner-compact flex-col pb-2 sm:h-scoreboard-corner">
                <span aria-hidden className="relative min-h-0 flex-1">
                  <span className="absolute bottom-2 left-1/2 block w-slanted-label-compact origin-bottom-left -rotate-45 truncate text-left text-xs font-medium tracking-normal text-text-muted sm:w-slanted-label">
                    {challenge.name}
                  </span>
                </span>
                {/* One continuous band per category: cells tint edge to edge and only the run ends round off. */}
                <span
                  aria-hidden
                  className={cx(
                    'flex flex-col',
                    categorySurfaceClasses[tone],
                    categoryTextClasses[tone],
                    run?.isFirst ? 'ml-1 rounded-l-md' : null,
                    run?.isLast ? 'mr-1 rounded-r-md' : null
                  )}
                >
                  <span className="pt-2 text-center text-sm font-medium tracking-normal tabular-nums">
                    {challenge.points}
                  </span>
                  <span className="flex h-6 items-start">
                    {run?.isFirst ? (
                      <span
                        className={cx(
                          'relative flex min-w-0 shrink-0 items-center gap-1 px-2 tracking-normal whitespace-nowrap',
                          categoryLabelCaps[Math.min(run.size, 8) - 1] ?? 'max-w-scoreboard-span-8'
                        )}
                      >
                        {run.size > 1 ? (
                          <CategoryIcon aria-hidden className="size-3 shrink-0" />
                        ) : null}
                        <span className="truncate">{definition.label}</span>
                      </span>
                    ) : null}
                  </span>
                </span>
                <span className="sr-only">{`${challenge.name}, ${definition.label}, ${challenge.points} points`}</span>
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
                  className={cx('min-w-16 text-center', stickySelf)}
                  inset="block"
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
