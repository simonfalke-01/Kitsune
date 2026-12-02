'use client';

import { useEffect, useState } from 'react';

import {
  Alert,
  Button,
  EmptyState,
  Sheet,
  SheetTrigger,
  Skeleton,
  StatusIndicator
} from '@/components/ui';
import { api } from '@/lib/api/client';
import type { components } from '@/lib/api/schema';

type Validation = components['schemas']['GitSyncResponse'];

const statuses = {
  queued: { label: 'Queued', tone: 'neutral' },
  validating: { label: 'Validating', tone: 'accent' },
  validated: { label: 'Validated', tone: 'success' },
  failed: { label: 'Failed', tone: 'danger' }
} as const;

const changeGroups = [
  { key: 'added', label: 'Added' },
  { key: 'changed', label: 'Changed' },
  { key: 'removed', label: 'Removed' }
] as const;

const receivedAt = new Intl.DateTimeFormat(undefined, {
  dateStyle: 'medium',
  timeStyle: 'short'
});

function ValidationEntry({ validation }: { validation: Validation }) {
  const status = statuses[validation.status];
  const changes = validation.changes;
  const groups = changes ? changeGroups.filter(({ key }) => changes[key].length > 0) : [];

  return (
    <li className="grid min-w-0 gap-2 py-3 ps-4">
      <div className="flex min-w-0 flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
        <p className="m-0 min-w-0 text-sm font-semibold wrap-anywhere">{validation.branch}</p>
        <StatusIndicator label={status.label} tone={status.tone} />
      </div>
      <div className="flex min-w-0 flex-wrap justify-between gap-x-4 gap-y-1 text-xs text-text-muted">
        <code className="font-mono wrap-anywhere">{validation.commit}</code>
        <time className="tabular-nums" dateTime={validation.queued_at}>
          {receivedAt.format(new Date(validation.queued_at))}
        </time>
      </div>
      {validation.problem ? (
        <p className="m-0 text-sm text-danger-text wrap-anywhere">{validation.problem}</p>
      ) : null}
      {validation.comparison_problem ? (
        <p className="m-0 text-sm text-warning-text wrap-anywhere">
          {validation.comparison_problem}
        </p>
      ) : null}
      {changes && groups.length > 0 ? (
        <dl className="m-0 grid gap-1 text-sm">
          {groups.map(({ key, label }) => (
            <div className="flex flex-wrap gap-x-2" key={key}>
              <dt className="font-medium">{label}</dt>
              <dd className="m-0 min-w-0 text-text-muted wrap-anywhere">
                {changes[key].join(', ')}
              </dd>
            </div>
          ))}
        </dl>
      ) : null}
      {changes && groups.length === 0 ? (
        <p className="m-0 text-sm text-text-muted">No challenge changes</p>
      ) : null}
    </li>
  );
}

function ValidationHistory({ eventId }: { eventId: string }) {
  const [validations, setValidations] = useState<Validation[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [isRefreshing, setIsRefreshing] = useState(true);
  const [refresh, setRefresh] = useState(0);

  useEffect(() => {
    const controller = new AbortController();
    let timer: ReturnType<typeof setTimeout>;

    async function load() {
      try {
        const result = await api.GET('/api/v1/events/{event_id}/challenge-source/syncs', {
          params: { path: { event_id: eventId } },
          signal: AbortSignal.any([controller.signal, AbortSignal.timeout(10000)])
        });
        if (controller.signal.aborted) return;
        if (result.data) setValidations(result.data);
        setFailed(!result.data);
      } catch {
        if (!controller.signal.aborted) setFailed(true);
      } finally {
        if (!controller.signal.aborted) {
          setIsRefreshing(false);
          scheduleVisibleRefresh();
        }
      }
    }

    function scheduleVisibleRefresh() {
      timer = setTimeout(() => {
        if (document.visibilityState === 'visible') void load();
        else scheduleVisibleRefresh();
      }, 5000);
    }

    void load();
    return () => {
      controller.abort();
      clearTimeout(timer);
    };
  }, [eventId, refresh]);

  const initialLoading = validations === null && isRefreshing;

  return (
    <div className="grid min-w-0 gap-3">
      <div className="flex justify-end">
        <Button
          isLoading={isRefreshing}
          onPress={() => {
            setIsRefreshing(true);
            setRefresh((request) => request + 1);
          }}
          tone="quiet"
        >
          Refresh
        </Button>
      </div>
      {failed ? (
        <Alert
          title={
            validations
              ? 'Validation history may be out of date'
              : 'Validation history is unavailable'
          }
          description="Check your connection, then refresh."
          tone="warning"
        />
      ) : null}
      {initialLoading ? (
        <div aria-label="Loading Git validations" className="grid gap-3" role="status">
          <Skeleton className="h-16 w-full" />
          <Skeleton className="h-16 w-full" />
        </div>
      ) : null}
      {validations?.length === 0 && !failed ? (
        <EmptyState
          description="Push a commit to the configured release branch."
          title="No Git validations yet"
        />
      ) : null}
      {validations && validations.length > 0 ? (
        <ol
          aria-label="Validation results"
          className="m-0 min-w-0 list-none divide-y divide-border-subtle border-s border-border p-0"
        >
          {validations.map((validation) => (
            <ValidationEntry key={validation.id} validation={validation} />
          ))}
        </ol>
      ) : null}
    </div>
  );
}

export function ChallengeSyncHistory({ eventId }: { eventId: string }) {
  return (
    <SheetTrigger>
      <Button tone="quiet">Git validation</Button>
      <Sheet title="Git validation">
        <ValidationHistory eventId={eventId} />
      </Sheet>
    </SheetTrigger>
  );
}
