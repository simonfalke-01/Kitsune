'use client';

import type { EventStandingSummary } from '@/app/event-standing-context';
import { Skeleton, Sparkline } from '@/components/ui';

interface EventStandingProps {
  standing: EventStandingSummary;
}

/** The one standing readout shared by every authenticated header. */
export function EventStanding({ standing }: EventStandingProps) {
  return (
    <div
      aria-label={`Rank ${standing.rank} of ${standing.totalCompetitors}`}
      className="hidden shrink-0 items-center gap-3 sm:flex md:hidden lg:flex"
      role="group"
    >
      <span
        aria-hidden
        className="kitsune-optical-center flex items-baseline gap-2 text-sm tabular-nums text-text-muted"
      >
        <span>rank</span>
        <span>
          <strong className="font-semibold text-text">{standing.rank}</strong> /{' '}
          {standing.totalCompetitors}
        </span>
      </span>
      {standing.scoreSeries ? (
        <span aria-hidden className="hidden lg:block">
          <Sparkline interpolation="step" series={standing.scoreSeries} />
        </span>
      ) : null}
    </div>
  );
}

/** Holds the readout's place while standing loads, so the header does not shift when it arrives. */
export function EventStandingPlaceholder() {
  return (
    <div aria-hidden className="hidden shrink-0 items-center gap-3 sm:flex md:hidden lg:flex">
      <Skeleton className="h-4 w-16" />
      <Skeleton className="hidden h-sparkline w-24 lg:block" />
    </div>
  );
}
