'use client';

import { useEffect, useId, useRef, useState } from 'react';

import {
  Alert,
  AlertDialog,
  Button,
  DialogTrigger,
  Disclosure,
  EmptyState,
  Skeleton,
  StatusIndicator,
  showToast,
  type StatusTone
} from '@/components/ui';
import { api, errorMessage } from '@/lib/api/client';
import type { components } from '@/lib/api/schema';

import { useSession } from '../../../session-context';
import { InstanceLogs } from './instance-logs';
import { SharedReplicas } from './shared-replicas';

type Target = { event_id: string; challenge_id: string };
type Instance = components['schemas']['ManagedInventoryEntry'];
type Inventory = components['schemas']['ManagedInventoryResponse'];
type Statistics = components['schemas']['ManagedStatisticsResponse'];

const states: Partial<
  Record<
    string,
    {
      label: string;
      tone: StatusTone;
      canStop: boolean;
    }
  >
> = {
  requested: { label: 'Queued', tone: 'neutral', canStop: true },
  provisioning: { label: 'Starting', tone: 'accent', canStop: true },
  ready: { label: 'Ready', tone: 'success', canStop: true },
  unhealthy: { label: 'Unhealthy', tone: 'danger', canStop: true },
  stopping: { label: 'Stopping', tone: 'warning', canStop: false },
  deleted: { label: 'Stopped', tone: 'neutral', canStop: false },
  failed: { label: 'Failed', tone: 'danger', canStop: false }
};

const expiry = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' });
const listPath = '/api/v1/events/{event_id}/challenges/{challenge_id}/instances';
const logStates = new Set(['provisioning', 'ready', 'unhealthy', 'stopping']);
const statisticsPath = '/api/v1/events/{event_id}/challenges/{challenge_id}/runtime-stats';
const sharedPath = '/api/v1/events/{event_id}/challenges/{challenge_id}/shared-instance';
const counts = [
  { key: 'ready', label: 'Ready' },
  { key: 'queued', label: 'Queued' },
  { key: 'starting', label: 'Starting' },
  { key: 'unhealthy', label: 'Unhealthy' },
  { key: 'stopping', label: 'Stopping' },
  { key: 'expired', label: 'Expired' }
] as const;

const agentWarnings = {
  unknown: 'Host check-in pending',
  offline: 'Challenge host offline',
  engine_unreachable: 'Container engine unreachable',
  connected: null
} satisfies Record<NonNullable<Instance['agent']>['availability'], string | null>;

function RuntimeStatistics({ statistics }: { statistics: Statistics }) {
  const hasActivity = counts.some(({ key }) => statistics.instances[key] > 0);
  if (!statistics.release_id && !hasActivity) {
    return <p className="m-0 text-sm text-text-muted">No managed release</p>;
  }

  return (
    <div className="grid min-w-0 gap-2">
      {hasActivity ? (
        <dl aria-label="Challenge activity" className="m-0 flex flex-wrap gap-x-4 gap-y-2 text-sm">
          {counts.map(({ key, label }) => {
            const value = statistics.instances[key];
            if (key === 'ready' && statistics.shared_replicas) return null;
            if (value === 0 && key !== 'ready' && key !== 'queued') return null;
            return (
              <div className="flex items-baseline gap-2" key={key}>
                <dt className="text-text-muted">{label}</dt>
                <dd className="m-0 font-medium tabular-nums">{value}</dd>
              </div>
            );
          })}
        </dl>
      ) : null}
      {statistics.pools.length > 0 ? (
        <Disclosure
          className="border-b border-border-subtle"
          density="compact"
          headingLevel={4}
          title="Event pool capacity"
        >
          <ul className="m-0 list-none divide-y divide-border-subtle px-3" role="list">
            {statistics.pools.map((pool) => (
              <li className="grid min-w-0 gap-1 py-2 text-sm" key={pool.id}>
                <div className="flex min-w-0 flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
                  <span className="font-medium text-text wrap-anywhere">{pool.id}</span>
                  {pool.enabled ? (
                    pool.accepts_requests ? null : (
                      <StatusIndicator label="Admission full" tone="warning" />
                    )
                  ) : (
                    <StatusIndicator label="Disabled" />
                  )}
                </div>
                <dl className="m-0 flex flex-wrap gap-x-4 gap-y-1 text-xs">
                  <div className="flex items-baseline gap-2">
                    <dt>Slots reserved</dt>
                    <dd className="m-0 tabular-nums">
                      {pool.reserved} of {pool.max_active}
                    </dd>
                  </div>
                  <div className="flex items-baseline gap-2">
                    <dt>Requests queued</dt>
                    <dd className="m-0 tabular-nums">{pool.queued}</dd>
                  </div>
                  {pool.warm_capacity > 0 || pool.warm_ready > 0 ? (
                    <div className="flex items-baseline gap-2">
                      <dt>Standbys ready</dt>
                      <dd className="m-0 tabular-nums">
                        {pool.warm_ready} of {pool.warm_capacity}
                      </dd>
                    </div>
                  ) : null}
                  {pool.warm_starting > 0 ? (
                    <div className="flex items-baseline gap-2">
                      <dt>Standbys starting</dt>
                      <dd className="m-0 tabular-nums">{pool.warm_starting}</dd>
                    </div>
                  ) : null}
                </dl>
              </li>
            ))}
          </ul>
        </Disclosure>
      ) : null}
    </div>
  );
}

type StopAction =
  { kind: 'instance' | 'replica'; id: string; owner: string } | { kind: 'stack' | 'pause' };

const stopActions = {
  instance: {
    label: 'Stop instance',
    cancel: 'Keep instance',
    description:
      'The owner loses access immediately. The challenge host removes the workload and its data.'
  },
  replica: {
    label: 'Stop replica',
    cancel: 'Keep replica',
    description:
      'Players lose access to this replica and its data is removed. Kitsune starts a replacement if needed to meet the target.'
  },
  stack: {
    label: 'Stop shared stack',
    cancel: 'Keep stack',
    description:
      'Players lose access immediately. The challenge host removes the shared workload and its data.'
  },
  pause: {
    label: 'Pause shared startup',
    cancel: 'Cancel',
    description: 'The shared stack stays off until an organizer starts it.'
  }
};

function StopInstance({
  action,
  target,
  onStopped
}: {
  action: StopAction;
  target: Target;
  onStopped: () => void;
}) {
  const { session } = useSession();
  const [open, setOpen] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const { label, cancel, description } = stopActions[action.kind];
  const title = action.kind === 'replica' ? `Stop ${action.owner.toLowerCase()}` : label;

  async function stop() {
    if (!session?.csrf_token) {
      setError('Your session has expired. Sign in again and retry.');
      return;
    }
    setPending(true);
    setError(null);
    try {
      const options = {
        headers: { 'x-csrf-token': session.csrf_token },
        signal: AbortSignal.timeout(10000)
      };
      const { response, error } =
        'id' in action
          ? await api.DELETE(`${listPath}/{instance_id}`, {
              ...options,
              params: { path: { ...target, instance_id: action.id } }
            })
          : await api.DELETE(sharedPath, { ...options, params: { path: target } });
      if (!response.ok) {
        setError(errorMessage(error, 'The request failed. Refresh and try again.'));
        return;
      }
      setOpen(false);
      showToast({
        title: action.kind === 'pause' ? 'Shared startup paused' : 'Stop requested',
        tone: 'success'
      });
      onStopped();
    } catch {
      setError('Could not confirm the stop request. Check your connection and try again.');
    } finally {
      setPending(false);
    }
  }

  return (
    <DialogTrigger
      isOpen={open}
      onOpenChange={(next) => {
        if (pending) return;
        setOpen(next);
        if (!next) setError(null);
      }}
    >
      <Button
        aria-label={action.kind === 'instance' ? `${label} for ${action.owner}` : title}
        size="small"
        tone="quiet-danger"
      >
        {label}
      </Button>
      <AlertDialog
        actions={
          <>
            <Button autoFocus isDisabled={pending} slot="close" tone="quiet">
              {cancel}
            </Button>
            <Button isLoading={pending} onPress={() => void stop()} tone="danger">
              {label}
            </Button>
          </>
        }
        description={description}
        title={`${title}?`}
      >
        {error ? <Alert title={error} tone="danger" /> : null}
      </AlertDialog>
    </DialogTrigger>
  );
}

function InstanceRow({
  instance,
  target,
  onStopped
}: {
  instance: Instance;
  target: Target;
  onStopped: () => void;
}) {
  const status = states[instance.state];
  const owner = instance.shared
    ? `Replica ${instance.shared_replica ?? 1}`
    : (instance.owner_name ?? (instance.team_id ? 'Unknown team' : 'Unknown player'));
  const canReadLogs = logStates.has(instance.state);
  const canStop = status?.canStop;
  const agent = canReadLogs ? instance.agent : null;
  const agentWarning = agent ? agentWarnings[agent.availability] : null;
  const serving = instance.shared_serving && instance.state === 'ready';
  const readyButUnconfirmed = agentWarning !== null && instance.state === 'ready';
  const cleanupFailed = instance.failure === 'cleanup_failed';
  const statusLabel = cleanupFailed
    ? 'Cleanup failed'
    : serving
      ? 'Serving'
      : (status?.label ?? 'Unknown');

  return (
    <li className="grid min-w-0 gap-2 py-3 ps-4">
      <div className="flex min-w-0 flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
        <p className="m-0 min-w-0 text-sm font-semibold wrap-anywhere">{owner}</p>
        <StatusIndicator
          label={readyButUnconfirmed ? 'Last known ready' : statusLabel}
          tone={readyButUnconfirmed ? 'neutral' : (status?.tone ?? 'neutral')}
        />
      </div>
      <dl className="m-0 grid min-w-0 gap-1 text-xs text-text-muted">
        <div className="flex min-w-0 flex-wrap gap-x-2">
          <dt>Instance</dt>
          <dd className="m-0 min-w-0 tabular-nums wrap-anywhere">{instance.id}</dd>
        </div>
        <div className="flex min-w-0 flex-wrap gap-x-2">
          <dt>Release</dt>
          <dd className="m-0 min-w-0 tabular-nums wrap-anywhere">{instance.release_id}</dd>
        </div>
        <div className="flex min-w-0 flex-wrap gap-x-2">
          <dt>Pool</dt>
          <dd className="m-0 min-w-0 wrap-anywhere">
            {instance.pool_id} ({instance.provider})
          </dd>
        </div>
        {agent?.name ? (
          <div className="flex min-w-0 flex-wrap gap-x-2">
            <dt>Host</dt>
            <dd className="m-0 min-w-0 wrap-anywhere">{agent.name}</dd>
          </div>
        ) : null}
      </dl>
      {agentWarning ? <StatusIndicator label={agentWarning} tone="warning" /> : null}
      {cleanupFailed ? (
        <p className="m-0 text-sm text-text-muted">The agent will retry. Check its journal.</p>
      ) : null}
      {instance.state !== 'failed' && instance.failure === 'startup_failed' ? (
        <p className="m-0 text-sm text-danger-text">Startup failed</p>
      ) : null}
      <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
        <span className="text-xs text-text-muted">
          {!instance.expires_at ? (
            'No scheduled expiry'
          ) : (
            <>
              Expiry{' '}
              <time className="tabular-nums" dateTime={instance.expires_at}>
                {expiry.format(new Date(instance.expires_at))}
              </time>
            </>
          )}
        </span>
        {canReadLogs || canStop ? (
          <div className="flex flex-wrap gap-1">
            {canReadLogs ? (
              <InstanceLogs owner={owner} target={{ ...target, instance_id: instance.id }} />
            ) : null}
            {canStop ? (
              <StopInstance
                action={{ kind: instance.shared ? 'replica' : 'instance', id: instance.id, owner }}
                onStopped={onStopped}
                target={target}
              />
            ) : null}
          </div>
        ) : null}
      </div>
    </li>
  );
}

export function ChallengeInstances({
  challengeId,
  eventId,
  showUnreleased
}: {
  challengeId: string;
  eventId: string;
  showUnreleased: boolean;
}) {
  const { session } = useSession();
  const [page, setPage] = useState<Inventory | null>(null);
  const [statistics, setStatistics] = useState<Statistics | null>(null);
  const [cursors, setCursors] = useState<string[]>([]);
  const [revision, setRevision] = useState(0);
  const [loading, setLoading] = useState(true);
  const [failed, setFailed] = useState(false);
  const [statisticsFailed, setStatisticsFailed] = useState(false);
  const [starting, setStarting] = useState(false);
  const [startError, setStartError] = useState<string | null>(null);
  const refreshId = useId();
  const restoreFocus = useRef(false);
  const before = cursors.at(-1);
  const target = { event_id: eventId, challenge_id: challengeId };

  useEffect(() => {
    const controller = new AbortController();
    async function load() {
      const path = { event_id: eventId, challenge_id: challengeId };
      const signal = AbortSignal.any([controller.signal, AbortSignal.timeout(10000)]);
      const [inventoryResult, statisticsResult] = await Promise.allSettled([
        api.GET(listPath, { params: { path, query: { before } }, signal }),
        api.GET(statisticsPath, { params: { path }, signal })
      ]);
      if (controller.signal.aborted) return;
      const inventoryData =
        inventoryResult.status === 'fulfilled' ? inventoryResult.value.data : undefined;
      const statisticsData =
        statisticsResult.status === 'fulfilled' ? statisticsResult.value.data : undefined;
      if (inventoryData) setPage(inventoryData);
      if (statisticsData) setStatistics(statisticsData);
      setFailed(!inventoryData);
      setStatisticsFailed(!statisticsData);
      setLoading(false);
    }

    void load();
    return () => controller.abort();
  }, [before, challengeId, eventId, revision]);

  useEffect(() => {
    if (!loading && restoreFocus.current) {
      restoreFocus.current = false;
      if (document.activeElement === document.body) document.getElementById(refreshId)?.focus();
    }
  }, [loading, refreshId]);

  function refresh() {
    setLoading(true);
    setRevision((revision) => revision + 1);
  }

  function afterStop() {
    restoreFocus.current = true;
    refresh();
  }

  function navigate(next: string[]) {
    setPage(null);
    setFailed(false);
    setLoading(true);
    setCursors(next);
  }

  async function startShared() {
    if (!session?.csrf_token) {
      setStartError('Your session has expired. Sign in again to start this stack.');
      return;
    }
    setStarting(true);
    setStartError(null);
    try {
      const { response, error } = await api.POST(sharedPath, {
        headers: { 'x-csrf-token': session.csrf_token },
        params: { path: target },
        signal: AbortSignal.timeout(10000)
      });
      if (!response.ok) {
        setStartError(errorMessage(error, 'Could not start the shared stack. Try again.'));
        return;
      }
      showToast({ title: 'Start requested', tone: 'success' });
      afterStop();
    } catch {
      setStartError('Could not confirm the start request. Check your connection and refresh.');
    } finally {
      setStarting(false);
    }
  }

  if (!showUnreleased && !statistics?.release_id && !page?.instances.length && !statisticsFailed)
    return null;
  const sharedState = statistics?.shared_state;
  const isShared = statistics?.delivery === 'shared';
  const replicaFailed = statistics?.shared_release_failed;

  return (
    <section aria-labelledby="challenge-instances-heading" className="grid min-w-0 gap-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="m-0 font-display text-lg font-semibold" id="challenge-instances-heading">
          Instances
        </h3>
        <div className="flex flex-wrap gap-1">
          {isShared && (!sharedState || replicaFailed) ? (
            <Button
              isPending={starting || loading}
              onPress={() => void startShared()}
              size="small"
              tone="secondary"
            >
              {replicaFailed ? 'Retry replica' : 'Start shared stack'}
            </Button>
          ) : null}
          {sharedState && states[sharedState]?.canStop ? (
            <StopInstance action={{ kind: 'stack' }} onStopped={afterStop} target={target} />
          ) : null}
          {isShared && !sharedState && !statistics.shared_paused ? (
            <StopInstance action={{ kind: 'pause' }} onStopped={afterStop} target={target} />
          ) : null}
          <Button
            aria-label="Refresh instances"
            id={refreshId}
            isLoading={loading}
            onPress={refresh}
            size="small"
            tone="quiet"
          >
            Refresh
          </Button>
        </div>
      </div>
      {isShared && statistics.shared_paused ? (
        <p className="m-0 text-sm text-text-muted">Automatic startup paused</p>
      ) : null}
      {startError ? (
        <Alert title="Shared stack is unavailable" description={startError} tone="warning" />
      ) : null}
      {statisticsFailed ? (
        <Alert
          title={
            statistics
              ? 'Runtime statistics may be out of date'
              : 'Runtime statistics are unavailable'
          }
          description="Check your connection, then refresh."
          tone="warning"
        />
      ) : null}
      {statistics?.shared_replicas ? (
        <SharedReplicas
          onSaved={(status) => {
            setStatistics((current) => current && { ...current, shared_replicas: status });
            refresh();
          }}
          releaseId={statistics.release_id}
          stale={statisticsFailed}
          status={statistics.shared_replicas}
          target={target}
        />
      ) : null}
      {statistics ? <RuntimeStatistics statistics={statistics} /> : null}
      {failed ? (
        <Alert
          title={
            page ? 'Instance inventory may be out of date' : 'Instance inventory is unavailable'
          }
          description="Check your connection, then refresh."
          tone="warning"
        />
      ) : null}
      {loading && !page ? (
        <div aria-label="Loading instances" role="status">
          <Skeleton className="h-16 w-full" />
        </div>
      ) : null}
      {page?.instances.length === 0 && !failed ? (
        <EmptyState
          title={
            statistics?.delivery === 'on_demand' ? 'No assigned instances' : 'No managed instances'
          }
        />
      ) : null}
      {page && page.instances.length > 0 ? (
        <ol
          className="m-0 min-w-0 list-none divide-y divide-border-subtle border-s border-border p-0"
          role="list"
        >
          {page.instances.map((instance) => (
            <InstanceRow
              instance={instance}
              key={instance.id}
              onStopped={afterStop}
              target={target}
            />
          ))}
        </ol>
      ) : null}
      {before || page?.next_before ? (
        <div aria-label="Instance pages" className="flex flex-wrap justify-end gap-2" role="group">
          <Button
            isDisabled={!before || loading}
            onPress={() => navigate(cursors.slice(0, -1))}
            size="small"
            tone="quiet"
          >
            Newer
          </Button>
          <Button
            isDisabled={!page?.next_before || loading}
            onPress={() => {
              if (page?.next_before) navigate([...cursors, page.next_before]);
            }}
            size="small"
            tone="quiet"
          >
            Older
          </Button>
        </div>
      ) : null}
    </section>
  );
}
