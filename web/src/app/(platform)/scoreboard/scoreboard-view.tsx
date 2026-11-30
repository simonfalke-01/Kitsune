'use client';

import { RefreshCw } from 'lucide-react';
import { usePathname, useSearchParams } from 'next/navigation';
import {
  type ReactNode,
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState
} from 'react';

import { useEvent } from '../../event-context';
import { useEventStanding } from '../../event-standing-context';
import { useRealtime } from '../../realtime-context';
import { useSession } from '../../session-context';
import { ScoreboardTable } from './scoreboard-table';
import {
  ScoreHistoryChart,
  scoreHistoryWindows,
  type ScoreHistoryWindowId
} from '@/components/charts/score-history-chart';
import { ScoreboardExport } from '@/components/charts/scoreboard-export';
import {
  Alert,
  Button,
  EmptyState,
  IconButton,
  SearchField,
  SegmentedControl,
  Select,
  Skeleton,
  Tooltip,
  TooltipTrigger
} from '@/components/ui';
import {
  api,
  errorMessage,
  type DivisionSummary,
  type ScoreHistory,
  type Scoreboard
} from '@/lib/api/client';
import { buildScoreboardMatrix } from '@/lib/scoreboard-matrix';
import {
  filterScoreboardRows,
  parseScoreboardUrlState,
  scoreHistoryPage,
  scoreHistoryPageSize,
  scoreboardSortOptions,
  sortScoreboardRows,
  type ScoreboardSortKind
} from '@/lib/scoreboard';
import { buildScoreHistorySeries, buildSparklineSeries } from '@/lib/visualization/score-history';

interface ScoreboardViewProps {
  initialDivisions: DivisionSummary[];
  initialError: string | null;
  initialEventId: string | null;
  initialHistory: ScoreHistory | null;
  initialScoreboard: Scoreboard | null;
}

type BoardLoadResult =
  | { error: string }
  | { divisions: DivisionSummary[]; history: ScoreHistory; scoreboard: Scoreboard };

async function fetchBoard(eventId: string, divisionId: string | null): Promise<BoardLoadResult> {
  try {
    const [scoreboardResult, historyResult, divisionResult] = await Promise.all([
      api.GET('/api/v1/events/{event_id}/scoreboard', {
        params: { path: { event_id: eventId }, query: { division_id: divisionId } }
      }),
      api.GET('/api/v1/events/{event_id}/score-history', {
        params: {
          path: { event_id: eventId },
          query: { division_id: divisionId, limit: scoreHistoryPageSize }
        }
      }),
      api.GET('/api/v1/events/{event_id}/divisions', {
        params: { path: { event_id: eventId } }
      })
    ]);

    if (!scoreboardResult.data || !historyResult.data) {
      return {
        error: errorMessage(
          scoreboardResult.error ?? historyResult.error,
          'The scoreboard could not be loaded.'
        )
      };
    }

    return {
      divisions: divisionResult.data ?? [],
      history: historyResult.data,
      scoreboard: scoreboardResult.data
    };
  } catch {
    return { error: 'The scoreboard could not be loaded. Check your connection and retry.' };
  }
}

function ScoreboardLoading() {
  return (
    <div aria-label="Loading scoreboard" className="grid gap-12" role="status">
      <Skeleton className="h-64 w-full" />
      <div className="grid gap-2">
        {Array.from({ length: 6 }, (_, index) => (
          <Skeleton className="h-12 w-full" key={index} />
        ))}
      </div>
    </div>
  );
}

/** The board is the page: no visible title, only notices that change how standings should be read. */
function ScoreboardFrame({
  children,
  isBoard = false,
  notices
}: {
  children: ReactNode;
  /** The board fills the card edge to edge; every other state keeps the card's inset. */
  isBoard?: boolean;
  notices?: ReactNode;
}) {
  return (
    <div className="flex flex-col gap-4 sm:min-h-0 sm:flex-1 sm:gap-0">
      <h1 className="sr-only">Scoreboard</h1>
      {notices ? <div className="grid gap-3 sm:p-4">{notices}</div> : null}
      {isBoard ? children : <div className="sm:p-6 lg:p-8">{children}</div>}
    </div>
  );
}

function ScoreboardBoard({
  initialDivisions,
  initialError,
  initialEventId,
  initialHistory,
  initialScoreboard
}: ScoreboardViewProps) {
  const pathname = usePathname();
  const searchParams = useSearchParams();
  const initialUrlState = parseScoreboardUrlState(new URLSearchParams(searchParams.toString()));
  const { selectedEvent, challenges: eventChallenges } = useEvent();
  const { latest } = useRealtime();
  const { can } = useSession();
  const { self } = useEventStanding();
  const selfCompetitorId = self?.id ?? null;
  const selectedEventId = selectedEvent?.id ?? null;
  const eventId = initialEventId;
  const [divisionId, setDivisionId] = useState<string | null>(initialUrlState.divisionId);
  const [divisions, setDivisions] = useState(initialDivisions);
  const [scoreboard, setScoreboard] = useState(initialScoreboard);
  const [history, setHistory] = useState(initialHistory);
  const [error, setError] = useState(initialError);
  const needsInitialLoad = Boolean(
    initialEventId && (!initialScoreboard || !initialHistory || initialUrlState.divisionId)
  );
  const [isLoading, setIsLoading] = useState(needsInitialLoad);
  const [activeCompetitorId, setActiveCompetitorId] = useState<string | null>(null);
  const [query, setQuery] = useState(initialUrlState.search);
  const [sort, setSort] = useState(initialUrlState.sort);
  const [windowId, setWindowId] = useState<ScoreHistoryWindowId>('event');
  /** Later rank windows of score history, keyed by page, fetched as their rows scroll into view. */
  const [historyPages, setHistoryPages] = useState<ReadonlyMap<number, ScoreHistory>>(new Map());
  const requestedPages = useRef(new Set<number>([0]));
  const normalizedQuery = query.trim().toLocaleLowerCase();
  const deferredQuery = useDeferredValue(normalizedQuery.length >= 2 ? normalizedQuery : '');
  const searchInputRef = useRef<HTMLInputElement>(null);
  const requestSequence = useRef(0);
  const initialLoad = useRef(false);
  const canManageScoreboard = can('scoreboard_manage');
  const filteredRows = useMemo(() => {
    return filterScoreboardRows(scoreboard?.rows ?? [], deferredQuery);
  }, [deferredQuery, scoreboard?.rows]);
  const sortedRows = useMemo(() => sortScoreboardRows(filteredRows, sort), [filteredRows, sort]);
  const sparklineByCompetitor = useMemo(() => {
    const series = buildScoreHistorySeries([
      ...(history?.series ?? []),
      ...[...historyPages.values()].flatMap((page) => page.series)
    ]);
    const latest = Math.max(0, ...series.flatMap((entry) => entry.points.map((point) => point.x)));
    return new Map(
      series.map((entry) => [entry.id, buildSparklineSeries({ ...entry, tone: 0 }, latest)])
    );
  }, [history?.series, historyPages]);
  const requestSparklines = useCallback(
    (rank: number) => {
      const page = scoreHistoryPage(rank);

      if (!eventId || requestedPages.current.has(page)) {
        return;
      }

      requestedPages.current.add(page);
      void api
        .GET('/api/v1/events/{event_id}/score-history', {
          params: {
            path: { event_id: eventId },
            query: {
              division_id: divisionId,
              limit: scoreHistoryPageSize,
              offset: page * scoreHistoryPageSize
            }
          }
        })
        .then((result) => {
          const data = result.data;

          if (!data) {
            requestedPages.current.delete(page);
            return;
          }

          setHistoryPages((current) => new Map(current).set(page, data));
        })
        .catch(() => {
          requestedPages.current.delete(page);
        });
    },
    [divisionId, eventId]
  );
  const matrix = useMemo(
    () => buildScoreboardMatrix(eventChallenges, scoreboard?.rows ?? []),
    [eventChallenges, scoreboard?.rows]
  );

  const updateUrl = useCallback(
    (nextSearch: string, nextDivisionId: string | null) => {
      const next = new URLSearchParams(searchParams.toString());

      if (nextSearch.trim().length >= 2) {
        next.set('search', nextSearch.trim());
      } else {
        next.delete('search');
      }

      if (nextDivisionId) {
        next.set('division', nextDivisionId);
      } else {
        next.delete('division');
      }

      const serialized = next.toString();
      // Native history keeps the URL shareable without re-requesting the server-rendered page per keystroke.
      window.history.replaceState(null, '', serialized ? `${pathname}?${serialized}` : pathname);
    },
    [pathname, searchParams]
  );

  const updateSortUrl = useCallback(
    (nextSort: ScoreboardSortKind) => {
      const next = new URLSearchParams(searchParams.toString());

      if (nextSort === 'rank') {
        next.delete('sort');
      } else {
        next.set('sort', nextSort);
      }

      const serialized = next.toString();
      // Native history keeps the URL shareable without re-requesting the server-rendered page per keystroke.
      window.history.replaceState(null, '', serialized ? `${pathname}?${serialized}` : pathname);
    },
    [pathname, searchParams]
  );

  const apply = useCallback((requestId: number, result: BoardLoadResult) => {
    if (requestId !== requestSequence.current) {
      return;
    }

    setIsLoading(false);

    if ('error' in result) {
      setError(result.error);
      return;
    }

    setError(null);
    requestedPages.current = new Set([0]);
    setHistoryPages(new Map());
    setScoreboard(result.scoreboard);
    setHistory(result.history);
    setDivisions(result.divisions);
  }, []);

  const load = useCallback(
    (nextEventId: string, nextDivisionId: string | null) => {
      const requestId = ++requestSequence.current;
      setIsLoading(true);
      setError(null);
      void fetchBoard(nextEventId, nextDivisionId).then((result) => apply(requestId, result));
    },
    [apply]
  );

  useEffect(() => {
    function handleSearchShortcut(event: globalThis.KeyboardEvent) {
      if ((event.metaKey || event.ctrlKey) && event.key.toLocaleLowerCase() === 'f') {
        event.preventDefault();
        searchInputRef.current?.focus();
        searchInputRef.current?.select();
      }
    }

    window.addEventListener('keydown', handleSearchShortcut);
    return () => {
      window.removeEventListener('keydown', handleSearchShortcut);
    };
  }, []);

  // The board remounts per event, so it loads once when the server did not seed it or a division was requested.
  useEffect(() => {
    if (initialLoad.current || !eventId) {
      return;
    }

    initialLoad.current = true;

    if (needsInitialLoad) {
      const requestId = ++requestSequence.current;
      void fetchBoard(eventId, divisionId).then((result) => apply(requestId, result));
    }
  }, [apply, divisionId, eventId, needsInitialLoad]);

  useEffect(() => {
    if (
      !latest ||
      !selectedEventId ||
      latest.event_id !== selectedEventId ||
      (latest.event.type !== 'score_changed' && latest.event.type !== 'scoreboard_control_changed')
    ) {
      return;
    }

    const refreshTimer = window.setTimeout(() => {
      load(selectedEventId, divisionId);
    }, 150);

    return () => {
      window.clearTimeout(refreshTimer);
    };
  }, [divisionId, latest, load, selectedEventId]);

  const retry = (
    <Button
      isLoading={isLoading}
      onPress={() => {
        if (selectedEvent) {
          load(selectedEvent.id, divisionId);
        }
      }}
      size="small"
      tone="secondary"
    >
      Retry
    </Button>
  );

  if (!selectedEvent) {
    return (
      <ScoreboardFrame>
        <EmptyState title="No event available" />
      </ScoreboardFrame>
    );
  }

  if (selectedEvent.id !== eventId || (isLoading && (!scoreboard || !history))) {
    return (
      <ScoreboardFrame>
        <ScoreboardLoading />
      </ScoreboardFrame>
    );
  }

  if (error && (!scoreboard || !history)) {
    return (
      <ScoreboardFrame>
        <Alert actions={retry} title={error} tone="danger" />
      </ScoreboardFrame>
    );
  }

  if (!scoreboard || !history) {
    return (
      <ScoreboardFrame>
        <EmptyState title="No standings yet" />
      </ScoreboardFrame>
    );
  }

  if (scoreboard.hidden && !canManageScoreboard) {
    return (
      <ScoreboardFrame>
        <EmptyState title="Organizers have hidden the scoreboard" />
      </ScoreboardFrame>
    );
  }

  const isFiltered = deferredQuery.length > 0;
  const toolbar = (withShortcut: boolean) => (
    <>
      {isFiltered ? (
        <span aria-live="polite" className="text-sm tabular-nums text-text-muted">
          {filteredRows.length} of {scoreboard.rows.length}
        </span>
      ) : null}
      <SearchField
        className="w-full sm:w-56"
        inputRef={withShortcut ? searchInputRef : undefined}
        label="Find competitor"
        labelHidden
        onChange={(value) => {
          setQuery(value);
          updateUrl(value, divisionId);
        }}
        placeholder="Find competitor"
        value={query}
      />
      {divisions.length > 0 ? (
        <Select
          className="min-w-menu"
          isDisabled={isLoading}
          label="Division"
          labelVisibility="hidden"
          onSelectionChange={(key) => {
            const nextDivisionId = String(key) === 'all' ? null : String(key);
            setDivisionId(nextDivisionId);
            updateUrl(query, nextDivisionId);
            load(selectedEvent.id, nextDivisionId);
          }}
          options={[
            { id: 'all', label: 'All divisions' },
            ...divisions.map((division) => ({ id: division.id, label: division.name }))
          ]}
          selectedKey={divisionId ?? 'all'}
        />
      ) : null}
      <Select
        className="min-w-menu"
        label="Sort by"
        labelVisibility="hidden"
        onSelectionChange={(key) => {
          const nextSort = scoreboardSortOptions.find((option) => option.id === key)?.id;
          if (!nextSort) {
            return;
          }
          setSort(nextSort);
          updateSortUrl(nextSort);
        }}
        options={scoreboardSortOptions.map((option) => ({
          id: option.id,
          label: `Sort by ${option.label.toLocaleLowerCase()}`
        }))}
        selectedKey={sort}
      />
      <SegmentedControl
        aria-label="Score history window"
        onChange={setWindowId}
        options={scoreHistoryWindows}
        value={windowId}
      />
    </>
  );
  const boardActions = (
    <>
      <ScoreboardExport
        eventName={selectedEvent.name}
        history={history}
        matrix={matrix}
        rows={sortedRows}
      />
      <TooltipTrigger>
        <IconButton
          isDisabled={isLoading}
          label="Refresh"
          onPress={() => {
            load(selectedEvent.id, divisionId);
          }}
        >
          <RefreshCw aria-hidden className="size-4" />
        </IconButton>
        <Tooltip>Refresh</Tooltip>
      </TooltipTrigger>
    </>
  );
  const chart = (height: 'fill' | 'standard') => (
    <ScoreHistoryChart
      activeCompetitorId={activeCompetitorId}
      emphasizedCompetitorId={selfCompetitorId}
      eventStart={selectedEvent.starts_at}
      height={height}
      history={history}
      onActiveCompetitorChange={setActiveCompetitorId}
      stroke={height === 'fill' ? 'fine' : 'regular'}
      windowId={windowId}
    />
  );

  return (
    <ScoreboardFrame
      isBoard
      notices={
        error || scoreboard.frozen || scoreboard.hidden ? (
          <>
            {error ? <Alert actions={retry} title={error} tone="danger" /> : null}
            {scoreboard.frozen ? (
              <Alert
                title={
                  canManageScoreboard
                    ? 'You see scores that competitors cannot see until the board is released'
                    : 'New scores stay concealed until organizers release the board'
                }
                tone="warning"
              />
            ) : null}
            {scoreboard.hidden ? (
              <Alert title="Competitors cannot see this scoreboard" tone="info" />
            ) : null}
          </>
        ) : null
      }
    >
      <section
        aria-busy={isLoading}
        aria-label="Standings"
        className="flex flex-col gap-4 sm:min-h-0 sm:flex-1"
      >
        <div className="flex shrink-0 flex-wrap items-center justify-end gap-2 sm:hidden">
          {toolbar(false)}
          {boardActions}
        </div>
        <div className="shrink-0 sm:hidden">{chart('standard')}</div>

        <ScoreboardTable
          activeCompetitorId={activeCompetitorId}
          corner={
            <div className="hidden items-start justify-between gap-4 sm:flex">
              <div className="pointer-events-auto h-scoreboard-corner w-scoreboard-identity shrink-0 bg-surface-sunken p-3">
                {chart('fill')}
              </div>
              <div className="pointer-events-auto flex min-w-0 flex-wrap items-center justify-end gap-2 p-3">
                {toolbar(true)}
                {boardActions}
              </div>
            </div>
          }
          emptyState={deferredQuery ? 'No competitors match this search' : 'No accepted solves yet'}
          matrix={matrix}
          onActiveCompetitorChange={setActiveCompetitorId}
          rows={sortedRows}
          selfCompetitorId={selfCompetitorId}
          onRowVisible={requestSparklines}
          sparklineByCompetitor={sparklineByCompetitor}
        />
      </section>
    </ScoreboardFrame>
  );
}

/** Remounts the board per event so switching events starts from a clean state. */
export function ScoreboardView(props: ScoreboardViewProps) {
  const { selectedEvent } = useEvent();
  const selectedEventId = selectedEvent?.id ?? null;
  const seeded = selectedEventId === props.initialEventId;

  return (
    <ScoreboardBoard
      key={selectedEventId ?? 'no-event'}
      {...(seeded
        ? props
        : {
            initialDivisions: [],
            initialError: null,
            initialEventId: selectedEventId,
            initialHistory: null,
            initialScoreboard: null
          })}
    />
  );
}
