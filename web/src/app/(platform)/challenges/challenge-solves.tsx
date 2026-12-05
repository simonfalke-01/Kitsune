'use client';

import { Check } from 'lucide-react';
import { type Ref, useRef } from 'react';

import { BloodBadge } from './challenge-blood-badge';
import type { FirstBloodHighlightColor } from './challenge-presentation';
import {
  formatSolveDelta,
  formatSolveElapsedTime,
  formatSolveTimestamp,
  type ChallengeSolveContext,
  type ChallengeSolveEntry
} from './challenge-solve-stub';
import { Alert, Avatar, Button, EmptyState, ScrollEdgeDock, Skeleton } from '@/components/ui';
import { cx } from '@/components/ui/styles';
import { competitorAvatarTone } from '@/lib/competitors';

type SolveViewState = 'error' | 'hidden' | 'loading' | 'ready';

const placementTextClasses = {
  1: 'text-podium-first',
  2: 'text-podium-second',
  3: 'text-podium-third'
} as const;

function ordinal(value: number): string {
  const remainder = value % 100;

  if (remainder >= 11 && remainder <= 13) {
    return `${value}th`;
  }

  const suffix = value % 10 === 1 ? 'st' : value % 10 === 2 ? 'nd' : value % 10 === 3 ? 'rd' : 'th';
  return `${value}${suffix}`;
}

function placement(entry: ChallengeSolveEntry): 1 | 2 | 3 | null {
  return entry.rank <= 3 ? (entry.rank as 1 | 2 | 3) : null;
}

interface SolveIdentityProps {
  avatarUrl?: string | null;
  caption?: string;
  competitorId: string;
  competitorName: string;
  isSelf?: boolean;
  size?: 'medium' | 'small';
}

function SolveIdentity({
  avatarUrl,
  caption,
  competitorId,
  competitorName,
  isSelf = false,
  size = 'medium'
}: SolveIdentityProps) {
  return (
    <span className="flex min-w-0 flex-1 items-center gap-3">
      <Avatar
        name={competitorName}
        size={size}
        src={avatarUrl}
        tone={competitorAvatarTone(competitorId)}
      />
      <span className="kitsune-optical-center grid min-w-0 gap-0">
        <strong className="truncate text-sm font-semibold text-text">
          {competitorName}
          {isSelf ? <span className="sr-only"> (you)</span> : null}
        </strong>
        {caption ? (
          <span className="truncate text-xs font-normal tabular-nums text-text-muted">
            {caption}
          </span>
        ) : null}
      </span>
    </span>
  );
}

interface SolveRowProps {
  entry: ChallengeSolveEntry;
  eventStartedAt: string | null;
  rowRef?: Ref<HTMLLIElement>;
}

function SolveRowContent({ entry, eventStartedAt }: Omit<SolveRowProps, 'rowRef'>) {
  const entryPlacement = placement(entry);

  return (
    <>
      <strong
        className={cx(
          'kitsune-optical-center w-8 shrink-0 text-right text-sm font-semibold tabular-nums text-text-muted',
          entryPlacement ? placementTextClasses[entryPlacement] : null,
          entry.isSelf ? 'text-accent-text' : null
        )}
      >
        {entryPlacement ? (
          <BloodBadge label={ordinal(entryPlacement)} place={entryPlacement} />
        ) : (
          `#${entry.rank}`
        )}
      </strong>
      <div className="flex min-w-0 flex-1 flex-col gap-1 @md:flex-row @md:items-center @md:gap-3">
        <SolveIdentity
          avatarUrl={entry.avatarUrl}
          caption={
            entry.isSelf ? 'You' : entry.globalRank ? `#${entry.globalRank} overall` : undefined
          }
          competitorId={entry.competitorId}
          competitorName={entry.competitorName}
        />
        <div className="kitsune-optical-center flex flex-wrap items-baseline gap-x-2 tabular-nums @md:grid @md:shrink-0 @md:justify-items-end @md:gap-1 @md:text-right">
          <strong className="text-sm font-medium text-text">
            {stripCaption(entry, eventStartedAt)}
          </strong>
          <time className="text-xs text-text-muted" dateTime={entry.solvedAt}>
            {formatSolveTimestamp(entry.solvedAt)}
          </time>
        </div>
      </div>
    </>
  );
}

function SolveRow({ entry, eventStartedAt, rowRef }: SolveRowProps) {
  return (
    <li
      aria-current={entry.isSelf ? 'true' : undefined}
      className={cx(
        'flex min-h-16 items-center gap-3 px-3 py-2',
        entry.isSelf ? 'border-l-2 border-accent bg-accent-subtle' : null
      )}
      ref={rowRef}
    >
      <SolveRowContent entry={entry} eventStartedAt={eventStartedAt} />
    </li>
  );
}

interface ChallengeSolvesProps {
  context: ChallengeSolveContext;
  frozen?: boolean;
  onLoadMore?: () => Promise<void>;
  onRetry?: () => void;
  pageFailed?: boolean;
  paging?: boolean;
  state?: SolveViewState;
}

export function ChallengeSolves({
  context,
  frozen,
  onLoadMore,
  onRetry,
  pageFailed,
  paging,
  state = 'ready'
}: ChallengeSolvesProps) {
  const selfRowRef = useRef<HTMLLIElement>(null);

  if (state === 'loading') {
    return (
      <div aria-label="Loading solve standings" className="grid gap-2" role="status">
        {Array.from({ length: 6 }, (_, index) => (
          <Skeleton className="h-16 w-full" key={index} />
        ))}
      </div>
    );
  }

  if (state === 'error') {
    return (
      <Alert
        title="Solve standings could not be loaded"
        tone="danger"
        actions={
          onRetry ? (
            <Button onPress={onRetry} size="small" tone="secondary">
              Retry
            </Button>
          ) : undefined
        }
      />
    );
  }

  if (state === 'hidden') {
    return <EmptyState title="Solve standings are hidden" />;
  }

  if (context.entries.length === 0) {
    return <EmptyState title={frozen ? 'No solves visible during the freeze' : 'No solves yet'} />;
  }

  return (
    <>
      {frozen ? <p className="m-0 px-3 pb-2 text-sm text-text-muted">Standings frozen</p> : null}
      <ol aria-label="Solve standings" className="m-0 grid list-none gap-0 p-0">
        {context.entries.map((entry) => (
          <SolveRow
            entry={entry}
            eventStartedAt={context.eventStartedAt}
            key={entry.id}
            rowRef={entry.isSelf ? selfRowRef : undefined}
          />
        ))}
      </ol>
      {onLoadMore ? (
        <div className="grid justify-items-start gap-2 px-3 py-2">
          {pageFailed ? (
            <p className="m-0 text-sm text-text-muted" role="status">
              Could not load more solves. Try again.
            </p>
          ) : null}
          <Button
            isLoading={paging}
            onPress={() => void onLoadMore()}
            size="small"
            tone="secondary"
          >
            Load more solves
          </Button>
        </div>
      ) : null}
      {context.selfEntry && context.entries.some((entry) => entry.isSelf) ? (
        <ScrollEdgeDock
          anchorRef={selfRowRef}
          className="flex min-h-16 items-center gap-3 border-l-2 border-accent bg-accent-subtle px-3 py-2 shadow-md"
          key={context.selfEntry.id}
        >
          <SolveRowContent entry={context.selfEntry} eventStartedAt={context.eventStartedAt} />
        </ScrollEdgeDock>
      ) : null}
    </>
  );
}

interface ChallengeSolveStripProps {
  context: ChallengeSolveContext;
}

function stripCaption(entry: ChallengeSolveEntry, eventStartedAt: string | null): string {
  if (entry.rank !== 1) return formatSolveDelta(entry.deltaMs);
  return eventStartedAt
    ? `First blood (${formatSolveElapsedTime(entry.solvedAt, eventStartedAt)})`
    : 'First blood';
}

/**
 * First three places plus the current competitor. A competitor already on the podium is marked
 * in place, so their identity appears once.
 */
export function ChallengeSolveStrip({ context }: ChallengeSolveStripProps) {
  const leaders = [1, 2, 3].map(
    (rank) => context.entries.find((entry) => entry.rank === rank) ?? null
  );
  const selfOnPodium = Boolean(context.selfEntry && context.selfEntry.rank <= 3);

  return (
    <section aria-label="Challenge solve context" className="@container">
      <ul
        className={cx(
          'm-0 grid list-none grid-cols-1 gap-x-4 gap-y-1 p-0 @xl:grid-flow-col @xl:grid-cols-2 @xl:grid-rows-2',
          selfOnPodium
            ? '@3xl:grid-flow-row @3xl:grid-cols-3 @3xl:grid-rows-1'
            : '@4xl:grid-flow-row @4xl:grid-cols-4 @4xl:grid-rows-1'
        )}
      >
        {leaders.map((entry, index) => {
          const entryPlacement = (index + 1) as 1 | 2 | 3;
          const isSelf = entry?.isSelf ?? false;

          return (
            <li
              aria-current={isSelf ? 'true' : undefined}
              className={cx(
                'flex min-h-12 min-w-0 items-center gap-3 border-l-2 px-3 py-2',
                isSelf ? 'border-accent bg-accent-subtle' : 'border-transparent'
              )}
              key={entryPlacement}
            >
              <span
                className={cx(
                  'kitsune-optical-center flex w-8 shrink-0 items-center justify-end gap-1 text-xs font-semibold',
                  entry ? placementTextClasses[entryPlacement] : 'text-text-muted'
                )}
              >
                {entry ? (
                  <BloodBadge label={ordinal(entryPlacement)} place={entryPlacement} />
                ) : (
                  ordinal(entryPlacement)
                )}
              </span>
              {entry ? (
                <SolveIdentity
                  avatarUrl={entry.avatarUrl}
                  caption={stripCaption(entry, context.eventStartedAt)}
                  competitorId={entry.competitorId}
                  competitorName={entry.competitorName}
                  isSelf={isSelf}
                  size="small"
                />
              ) : (
                <span className="kitsune-optical-center text-sm text-text-muted">Open</span>
              )}
            </li>
          );
        })}
        {selfOnPodium ? null : (
          <li
            aria-current="true"
            className="flex min-h-12 min-w-0 items-center gap-3 border-l-2 border-accent bg-accent-subtle px-3 py-2"
          >
            <span className="kitsune-optical-center w-8 shrink-0 text-right text-xs font-semibold text-accent-text">
              {context.selfEntry ? ordinal(context.selfEntry.rank) : 'You'}
            </span>
            <SolveIdentity
              avatarUrl={context.currentCompetitor.avatarUrl}
              caption={
                context.selfEntry
                  ? stripCaption(context.selfEntry, context.eventStartedAt)
                  : 'Unsolved'
              }
              competitorId={context.currentCompetitor.id}
              competitorName={context.currentCompetitor.name}
              isSelf
              size="small"
            />
          </li>
        )}
      </ul>
    </section>
  );
}

const solvedStatusLabels = {
  1: 'First blood',
  2: 'Second blood',
  3: 'Third blood'
} as const;

const solvedStatusClasses = {
  2: 'text-podium-second',
  3: 'text-podium-third'
} as const;

interface ChallengeSolvedSummaryProps {
  bloodRank: 1 | 2 | 3 | null;
  firstBloodHighlightColor: FirstBloodHighlightColor;
  label: string;
  solvedAt: string | null;
}

/** Replaces the completed flag field in place: same label slot, field silhouette, and text origin. */
export function ChallengeSolvedSummary({
  bloodRank,
  firstBloodHighlightColor,
  label,
  solvedAt
}: ChallengeSolvedSummaryProps) {
  return (
    <div className="grid gap-2" data-first-blood={bloodRank === 1 || undefined}>
      <span className="text-sm font-medium text-text">{label}</span>
      <div className="flex h-control items-center justify-between gap-4 rounded-md bg-surface-sunken px-3">
        <span
          className={cx(
            'kitsune-optical-center inline-flex min-w-0 items-center gap-2 text-sm font-semibold',
            bloodRank === 1
              ? 'kitsune-first-blood-copy'
              : bloodRank
                ? solvedStatusClasses[bloodRank]
                : 'text-success-text'
          )}
          data-first-blood-color={bloodRank === 1 ? firstBloodHighlightColor : undefined}
        >
          {bloodRank ? (
            <BloodBadge place={bloodRank} />
          ) : (
            <Check aria-hidden className="size-4 shrink-0" />
          )}
          {bloodRank ? solvedStatusLabels[bloodRank] : 'Solved'}
        </span>
        {solvedAt ? (
          <time
            className="kitsune-optical-center shrink-0 text-sm tabular-nums text-text-muted"
            dateTime={solvedAt}
          >
            {formatSolveTimestamp(solvedAt)}
          </time>
        ) : null}
      </div>
    </div>
  );
}
