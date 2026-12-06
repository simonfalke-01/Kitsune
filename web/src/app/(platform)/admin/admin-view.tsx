'use client';

import { useEffect, useState } from 'react';

import { useEvent } from '../../event-context';
import { useRealtime } from '../../realtime-context';
import { useSession } from '../../session-context';
import { PageHeader } from '@/components/layout/page-header';
import { cx } from '@/components/ui/styles';
import { Alert, Button, EmptyState, Select, Switch, showToast } from '@/components/ui';
import {
  api,
  errorMessage,
  type EventSummary,
  type HealthSummary,
  type ReadinessSummary
} from '@/lib/api/client';
import { eventPhaseLabel } from '@/lib/events';

import { ChallengeHosts } from './challenge-hosts';

interface AdminViewProps {
  initialError: string | null;
  initialHealth: HealthSummary | null;
  initialReadiness: ReadinessSummary | null;
}

const lifecycleOptions = [
  {
    id: 'draft',
    label: 'Draft'
  },
  {
    id: 'scheduled',
    label: 'Scheduled'
  },
  {
    id: 'live',
    label: 'Live'
  },
  {
    id: 'paused',
    label: 'Paused'
  },
  {
    id: 'ended',
    label: 'Ended'
  },
  {
    id: 'archived',
    label: 'Archived'
  }
] as const;

const lifecycleEffects: Readonly<Record<string, string>> = {
  archived: 'Read-only. Competitors cannot open it.',
  draft: 'Hidden from competitors.',
  ended: 'Submissions are closed. Standings stay visible.',
  live: 'Competitors can submit flags.',
  paused: 'Submissions are on hold. Challenges stay visible.',
  scheduled: 'Visible to competitors before it opens.'
};

function EventControls({ event }: { event: EventSummary }) {
  const { refresh } = useEvent();
  const { session } = useSession();
  const [state, setState] = useState(event.state);
  const [scoreboardHidden, setScoreboardHidden] = useState(event.scoreboard_hidden);
  const [scoreboardFrozen, setScoreboardFrozen] = useState(event.scoreboard_frozen);
  const [pendingAction, setPendingAction] = useState<'scoreboard' | 'state' | null>(null);
  const [error, setError] = useState<string | null>(null);

  const updateState = async () => {
    if (!session?.csrf_token) {
      setError('The session could not authorize this action. Sign in again.');
      return;
    }

    setPendingAction('state');
    setError(null);

    try {
      const result = await api.PATCH('/api/v1/events/{event_id}/state', {
        body: {
          state: state as 'archived' | 'draft' | 'ended' | 'live' | 'paused' | 'scheduled'
        },
        headers: { 'x-csrf-token': session.csrf_token },
        params: { path: { event_id: event.id } }
      });

      if (!result.data) {
        setError(errorMessage(result.error, 'The event state could not be changed.'));
        return;
      }

      await refresh();
      showToast({ title: 'Event state changed', tone: 'success' });
    } catch {
      setError('The event state could not be changed. Check your connection and retry.');
    } finally {
      setPendingAction(null);
    }
  };

  /** Switches take effect immediately; a failed write restores the previous position. */
  const updateScoreboard = async (next: { frozen: boolean; hidden: boolean }) => {
    if (!session?.csrf_token) {
      setError('The session could not authorize this action. Sign in again.');
      return;
    }

    const previous = { frozen: scoreboardFrozen, hidden: scoreboardHidden };
    setScoreboardFrozen(next.frozen);
    setScoreboardHidden(next.hidden);
    setPendingAction('scoreboard');
    setError(null);

    try {
      const result = await api.PATCH('/api/v1/events/{event_id}/scoreboard-controls', {
        body: next,
        headers: { 'x-csrf-token': session.csrf_token },
        params: { path: { event_id: event.id } }
      });

      if (!result.data) {
        setScoreboardFrozen(previous.frozen);
        setScoreboardHidden(previous.hidden);
        setError(errorMessage(result.error, 'Scoreboard visibility could not be changed.'));
        return;
      }

      await refresh();
    } catch {
      setScoreboardFrozen(previous.frozen);
      setScoreboardHidden(previous.hidden);
      setError('Scoreboard visibility could not be changed. Check your connection and retry.');
    } finally {
      setPendingAction(null);
    }
  };

  return (
    <div aria-busy={pendingAction !== null} className="grid gap-12">
      {error ? <Alert title={error} tone="danger" /> : null}

      <section aria-labelledby="event-state-title" className="grid max-w-detail gap-4">
        <h2
          className="m-0 font-display text-lg font-semibold tracking-tight text-text"
          id="event-state-title"
        >
          Event state
        </h2>
        <div className="flex flex-wrap items-end gap-3">
          <Select
            className="min-w-menu"
            isDisabled={pendingAction !== null}
            label="State"
            labelVisibility="hidden"
            onSelectionChange={(key) => {
              setState(String(key));
            }}
            options={lifecycleOptions}
            selectedKey={state}
          />
          <Button
            isDisabled={state === event.state}
            isLoading={pendingAction === 'state'}
            onPress={() => {
              void updateState();
            }}
            tone="secondary"
          >
            Change state
          </Button>
        </div>
        <p className="m-0 text-sm text-text-muted">{lifecycleEffects[state] ?? null}</p>
      </section>

      <section aria-labelledby="scoreboard-controls-title" className="grid max-w-detail gap-4">
        <h2
          className="m-0 font-display text-lg font-semibold tracking-tight text-text"
          id="scoreboard-controls-title"
        >
          Scoreboard
        </h2>
        <div className="grid gap-6">
          <Switch
            description="Competitors see that standings are hidden. You still see them."
            isDisabled={pendingAction !== null}
            isSelected={scoreboardHidden}
            label="Hide scoreboard"
            onChange={(hidden) => {
              void updateScoreboard({ frozen: scoreboardFrozen, hidden });
            }}
          />
          <Switch
            description="New scores stay hidden from competitors until you unfreeze."
            isDisabled={pendingAction !== null}
            isSelected={scoreboardFrozen}
            label="Freeze scoreboard"
            onChange={(frozen) => {
              void updateScoreboard({ frozen, hidden: scoreboardHidden });
            }}
          />
        </div>
      </section>
    </div>
  );
}

function useMinuteClock(): number | null {
  const [now, setNow] = useState<number | null>(null);

  useEffect(() => {
    const tick = () => setNow(Date.now());
    tick();
    const timer = window.setInterval(tick, 30_000);
    return () => window.clearInterval(timer);
  }, []);

  return now;
}

export function AdminView({ initialError, initialHealth, initialReadiness }: AdminViewProps) {
  const { selectedEvent } = useEvent();
  const { isConnected } = useRealtime();
  const { can } = useSession();
  const [health, setHealth] = useState(initialHealth);
  const [readiness, setReadiness] = useState(initialReadiness);
  const [error, setError] = useState(initialError);
  const [isLoading, setIsLoading] = useState(false);
  const now = useMinuteClock();

  const refreshHealth = async () => {
    setIsLoading(true);
    setError(null);

    try {
      const [healthResult, readinessResult] = await Promise.all([
        api.GET('/health'),
        api.GET('/ready')
      ]);

      if (!healthResult.data || !readinessResult.data) {
        setError('Platform health could not be loaded. Retry in a moment.');
        return;
      }

      setHealth(healthResult.data);
      setReadiness(readinessResult.data);
    } catch {
      setError('Platform health could not be loaded. Check your connection and retry.');
    } finally {
      setIsLoading(false);
    }
  };

  const canManageEvent = can('event_manage');
  const canManageHosts = can('instance_manage');
  if (!canManageEvent && !canManageHosts) {
    return <Alert title="Live operations are unavailable for this account." tone="danger" />;
  }

  const checks = [
    { label: 'API', ok: health?.status === 'ok' },
    { label: 'Database', ok: readiness?.postgres === 'ready' },
    { label: 'Realtime updates', ok: isConnected }
  ];
  const stateLabel = lifecycleOptions.find((option) => option.id === selectedEvent?.state)?.label;
  const phase = selectedEvent && now !== null ? eventPhaseLabel(selectedEvent, now) : null;

  return (
    <div className="grid gap-12">
      <PageHeader
        meta={phase && phase !== stateLabel ? <span>{phase}</span> : null}
        title={selectedEvent?.name ?? 'Live operations'}
      />

      <div className="grid gap-12 xl:grid-cols-3">
        <div className="grid min-w-0 content-start gap-12 xl:col-span-2" key={selectedEvent?.id}>
          {selectedEvent ? (
            <>
              {canManageEvent ? <EventControls event={selectedEvent} /> : null}
              {canManageHosts ? <ChallengeHosts eventId={selectedEvent.id} /> : null}
            </>
          ) : (
            <EmptyState title="No event to operate" />
          )}
        </div>

        <section aria-labelledby="platform-health-title" className="grid content-start gap-4">
          <div className="flex items-center justify-between gap-4">
            <h2
              className="m-0 font-display text-lg font-semibold tracking-tight text-text"
              id="platform-health-title"
            >
              Health
            </h2>
            <Button
              isLoading={isLoading}
              onPress={() => {
                void refreshHealth();
              }}
              size="small"
              tone="quiet"
            >
              Refresh
            </Button>
          </div>
          {error ? <Alert title={error} tone="danger" /> : null}
          <dl className="m-0 grid gap-0">
            {checks.map((check) => (
              <div
                className="flex items-baseline justify-between gap-4 border-b border-border-subtle py-3 last:border-b-0"
                key={check.label}
              >
                <dt className="text-sm text-text">{check.label}</dt>
                <dd
                  className={cx(
                    'm-0 text-sm font-medium',
                    check.ok ? 'text-text-muted' : 'text-danger-text'
                  )}
                >
                  {check.ok ? 'Ready' : 'Unavailable'}
                </dd>
              </div>
            ))}
          </dl>
        </section>
      </div>
    </div>
  );
}
