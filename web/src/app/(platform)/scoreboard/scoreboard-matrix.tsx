'use client';

import { CircleCheck } from 'lucide-react';

import { categoryRailClasses, challengeCategoryDefinition } from '../challenges/challenge-category';
import {
  Link,
  Table,
  TableBody,
  TableCell,
  TableColumn,
  TableHeader,
  TableRow
} from '@/components/ui';
import { cx } from '@/components/ui/styles';
import type { ScoreboardRow } from '@/lib/api/client';
import { competitorProfileHref, parseCompetitorKind } from '@/lib/competitors';
import type { ScoreboardMatrix } from '@/lib/scoreboard-matrix';

interface ScoreboardMatrixProps {
  matrix: ScoreboardMatrix;
  rows: readonly ScoreboardRow[];
  selfCompetitorId: string | null;
}

export function ScoreboardMatrixTable({ matrix, rows, selfCompetitorId }: ScoreboardMatrixProps) {
  return (
    <Table
      aria-label="Solve matrix"
      wrapperClassName="max-h-workspace overflow-y-auto"
      wrapperLabel="Scrollable solve matrix"
    >
      <TableHeader>
        <TableColumn className="sticky left-0 z-sticky bg-surface-sunken" isRowHeader>
          Competitor
        </TableColumn>
        {matrix.challenges.map((challenge) => {
          const tone = challengeCategoryDefinition(challenge.category).tone;

          return (
            <TableColumn
              className={cx('w-24 border-b-2', categoryRailClasses[tone])}
              key={challenge.id}
            >
              <span className="relative block truncate">
                {challenge.name}
                <span className="sr-only">
                  {`, ${challenge.category}, ${challenge.points} points`}
                </span>
              </span>
            </TableColumn>
          );
        })}
      </TableHeader>
      <TableBody
        emptyState={
          matrix.challenges.length === 0
            ? 'No published challenges yet.'
            : 'No accepted solves yet.'
        }
      >
        {rows.map((row) => {
          const solved = matrix.solvedByCompetitor.get(row.competitor_id) ?? new Set<string>();
          const kind = parseCompetitorKind(row.competitor_kind);
          const isSelf = row.competitor_id === selfCompetitorId;

          return (
            <TableRow
              appearance="static"
              className={isSelf ? 'bg-accent-subtle' : undefined}
              id={row.competitor_id}
              key={row.competitor_id}
            >
              <TableCell
                className={cx('sticky left-0 z-sticky', isSelf ? 'bg-accent-subtle' : 'bg-surface')}
              >
                <span className="flex items-center gap-2">
                  <span className="text-text-muted tabular-nums">#{row.rank}</span>
                  {kind ? (
                    <Link href={competitorProfileHref(kind, row.competitor_id)} tone="current">
                      {row.name}
                    </Link>
                  ) : (
                    <span className="font-medium">{row.name}</span>
                  )}
                </span>
              </TableCell>
              {matrix.challenges.map((challenge) =>
                solved.has(challenge.id) ? (
                  <TableCell className="text-center" key={challenge.id}>
                    <span className="relative inline-flex">
                      <CircleCheck aria-hidden className="size-4 text-success" />
                      <span className="sr-only">Solved</span>
                    </span>
                  </TableCell>
                ) : (
                  <TableCell key={challenge.id} />
                )
              )}
            </TableRow>
          );
        })}
      </TableBody>
    </Table>
  );
}
