'use client';

import { useEffect, useRef, useState } from 'react';

import {
  Alert,
  Button,
  CodeBlock,
  EmptyState,
  Sheet,
  SheetTrigger,
  Skeleton
} from '@/components/ui';
import { api, errorMessage } from '@/lib/api/client';
import type { components } from '@/lib/api/schema';

import { useSession } from '../../../session-context';

type LogSnapshot = components['schemas']['RuntimeLogsResponse'];
type LogTarget = { event_id: string; challenge_id: string; instance_id: string };

export function InstanceLogs({ target, owner }: { target: LogTarget; owner: string }) {
  const { session } = useSession();
  const [snapshot, setSnapshot] = useState<LogSnapshot | null>(null);
  const [loading, setLoading] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const pending = useRef<AbortController | null>(null);

  useEffect(() => () => pending.current?.abort(), []);

  async function load() {
    if (!session?.csrf_token) {
      setProblem('Your session has expired. Sign in again to read logs.');
      return;
    }
    pending.current?.abort();
    const controller = new AbortController();
    pending.current = controller;
    setLoading(true);
    setProblem(null);
    try {
      const { data, error } = await api.POST(
        '/api/v1/events/{event_id}/challenges/{challenge_id}/instances/{instance_id}/logs',
        {
          params: { path: target },
          headers: { 'x-csrf-token': session.csrf_token },
          signal: AbortSignal.any([controller.signal, AbortSignal.timeout(24000)])
        }
      );
      if (controller.signal.aborted) return;
      if (data) setSnapshot(data);
      else
        setProblem(errorMessage(error, 'Check that the challenge agent is running and refresh.'));
    } catch {
      if (!controller.signal.aborted) setProblem('Check your connection and refresh.');
    } finally {
      if (!controller.signal.aborted) setLoading(false);
    }
  }

  return (
    <SheetTrigger
      onOpenChange={(open) => {
        if (open) {
          void load();
        } else {
          pending.current?.abort();
          setSnapshot(null);
          setLoading(false);
          setProblem(null);
        }
      }}
    >
      <Button aria-label={`Logs for ${owner}`} size="small" tone="quiet">
        Logs
      </Button>
      <Sheet
        description={<span className="wrap-anywhere">{owner}</span>}
        footer={
          <Button isPending={loading} onPress={() => void load()} tone="secondary">
            Refresh
          </Button>
        }
        title="Instance logs"
      >
        <div aria-busy={loading} className="grid min-w-0 gap-3">
          {problem ? (
            <Alert
              description={problem}
              title={snapshot ? 'Logs may be out of date' : 'Logs are unavailable'}
              tone="warning"
            />
          ) : null}
          {loading && !snapshot ? (
            <div aria-label="Collecting logs" role="status">
              <Skeleton className="h-24 w-full" />
            </div>
          ) : null}
          {snapshot?.truncated ? (
            <p className="m-0 text-sm text-text-muted">Earlier output was omitted</p>
          ) : null}
          {snapshot ? (
            snapshot.output.trim() ? (
              <CodeBlock code={snapshot.output} label="Output" wrap />
            ) : (
              <EmptyState title="No recent output" />
            )
          ) : null}
        </div>
      </Sheet>
    </SheetTrigger>
  );
}
