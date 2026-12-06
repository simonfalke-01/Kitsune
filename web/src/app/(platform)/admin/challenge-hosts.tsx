'use client';

import { useEffect, useState } from 'react';

import { Alert, Button, EmptyState, Skeleton, StatusIndicator, Switch } from '@/components/ui';
import { api, errorMessage } from '@/lib/api/client';
import type { components } from '@/lib/api/schema';

import { useSession } from '../../session-context';

type Host = components['schemas']['RuntimeAgentListEntry'];
type HostPage = components['schemas']['RuntimeAgentList'];

const path = '/api/v1/events/{event_id}/runtime/agents';
const availability = {
  connected: { label: 'Connected', tone: 'success' },
  offline: { label: 'Offline', tone: 'danger' },
  engine_unreachable: { label: 'Engine unreachable', tone: 'warning' },
  unknown: { label: 'Check-in pending', tone: 'neutral' }
} as const;

export function ChallengeHosts({ eventId }: { eventId: string }) {
  const { session } = useSession();
  const [page, setPage] = useState<HostPage | null>(null);
  const [cursors, setCursors] = useState<string[]>([]);
  const [revision, setRevision] = useState(0);
  const [loading, setLoading] = useState(true);
  const [pending, setPending] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const before = cursors.at(-1);

  useEffect(() => {
    const controller = new AbortController();
    async function load() {
      try {
        const { data } = await api.GET(path, {
          params: { path: { event_id: eventId }, query: { before } },
          signal: AbortSignal.any([controller.signal, AbortSignal.timeout(10000)])
        });
        if (controller.signal.aborted) return;
        if (data) setPage(data);
        else setError('Challenge hosts are unavailable. Refresh to retry.');
      } catch {
        if (!controller.signal.aborted) setError('Could not reach the platform. Refresh to retry.');
      } finally {
        if (!controller.signal.aborted) setLoading(false);
      }
    }
    void load();
    return () => controller.abort();
  }, [before, eventId, revision]);

  function navigate(next: string[]) {
    setError(null);
    setLoading(true);
    // Refresh the count even if the requested cursor is unchanged.
    setRevision((current) => current + 1);
    if (next.at(-1) !== before) setPage(null);
    setCursors(next);
  }

  async function update(host: Host, acceptsPlacements: boolean) {
    if (!session?.csrf_token) {
      setError('Your session has expired. Sign in again and retry.');
      return;
    }
    setPending(host.id);
    setError(null);
    try {
      const { data, error } = await api.PUT(`${path}/{agent_id}/placement`, {
        params: { path: { event_id: eventId, agent_id: host.id } },
        body: { accepts_placements: acceptsPlacements },
        headers: { 'x-csrf-token': session.csrf_token },
        signal: AbortSignal.timeout(10000)
      });
      if (!data) {
        setError(errorMessage(error, 'Could not update placement. Refresh to check the host.'));
        return;
      }
      setPage(
        (current) =>
          current && {
            ...current,
            agents: current.agents.map((row) => (row.id === host.id ? { ...row, ...data } : row))
          }
      );
    } catch {
      setError('Could not confirm the placement change. Refresh to check the host.');
    } finally {
      setPending(null);
    }
  }

  return (
    <section aria-labelledby="challenge-hosts-title" className="grid min-w-0 gap-4">
      <div className="flex items-center justify-between gap-4">
        <h2
          className="m-0 font-display text-lg font-semibold tracking-tight"
          id="challenge-hosts-title"
        >
          Challenge hosts
        </h2>
        <Button
          aria-label="Refresh challenge hosts"
          isLoading={loading}
          isDisabled={pending !== null}
          onPress={() => navigate(cursors)}
          size="small"
          tone="quiet"
        >
          Refresh
        </Button>
      </div>
      {error ? <Alert title={error} tone="warning" /> : null}
      {loading && !page ? (
        <div role="status" aria-label="Loading challenge hosts">
          <Skeleton className="h-16 w-full" />
        </div>
      ) : null}
      {page?.agents.length === 0 ? <EmptyState title="No challenge hosts have checked in" /> : null}
      {page && page.agents.length > 0 ? (
        <ul
          className="m-0 list-none divide-y divide-border-subtle border-s border-border p-0"
          role="list"
        >
          {page.agents.map((host) => {
            const name = host.name ?? host.id;
            return (
              <li
                aria-busy={pending === host.id}
                className="grid min-w-0 gap-2 py-3 ps-3"
                key={host.id}
              >
                <div className="flex flex-wrap items-baseline justify-between gap-2">
                  <p className="m-0 min-w-0 text-sm font-semibold wrap-anywhere">{name}</p>
                  <StatusIndicator {...availability[host.availability]} />
                </div>
                <p className="m-0 text-sm text-text-muted tabular-nums">
                  {host.active_assignments}{' '}
                  {host.active_assignments === 1 ? 'assignment' : 'assignments'}
                </p>
                <Switch
                  aria-label={`Accept new workloads on ${name}`}
                  isReadOnly={loading || pending !== null}
                  isSelected={host.accepts_placements}
                  label="Accept new workloads"
                  onChange={(checked) => void update(host, checked)}
                />
              </li>
            );
          })}
        </ul>
      ) : null}
      {cursors.length > 0 || page?.next_before ? (
        <div className="flex flex-wrap gap-2">
          <Button
            isDisabled={loading || pending !== null || cursors.length === 0}
            onPress={() => navigate(cursors.slice(0, -1))}
            size="small"
            tone="secondary"
          >
            Previous
          </Button>
          <Button
            isDisabled={loading || pending !== null || !page?.next_before}
            onPress={() => {
              if (page?.next_before) navigate([...cursors, page.next_before]);
            }}
            size="small"
            tone="secondary"
          >
            Next
          </Button>
        </div>
      ) : null}
    </section>
  );
}
