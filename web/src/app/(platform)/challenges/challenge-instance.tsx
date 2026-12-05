'use client';

import { useEffect, useRef, useState } from 'react';

import {
  Alert,
  AlertDialog,
  Button,
  CodeBlock,
  DialogTrigger,
  Disclosure,
  Link,
  StatusIndicator,
  type StatusTone
} from '@/components/ui';

import { formatSolveTimestamp } from './challenge-solve-stub';
import type { ChallengeInstanceActions, InstanceResult, ManagedInstance } from './challenge-types';

type Delivery = 'on_demand' | 'shared';

interface ChallengeInstanceProps {
  actions?: ChallengeInstanceActions;
  active: boolean;
  challengeId: string;
  delivery?: Delivery | null;
  eventId: string;
}

const states: Partial<Record<string, { label: string; tone: StatusTone }>> = {
  requested: { label: 'Waiting for capacity', tone: 'warning' },
  provisioning: { label: 'Starting', tone: 'warning' },
  ready: { label: 'Ready', tone: 'success' },
  unhealthy: { label: 'Connection interrupted', tone: 'warning' },
  stopping: { label: 'Stopping', tone: 'warning' },
  failed: { label: 'Startup failed', tone: 'danger' },
  deleted: { label: 'Stopped', tone: 'neutral' }
};

function statusMessage(status: number) {
  switch (status) {
    case 401:
      return 'Sign in again to check this instance.';
    case 403:
      return 'Your account cannot access this instance.';
    case 404:
      return 'This challenge is unavailable.';
    case 409:
      return 'Instance access is closed for this event.';
    case 422:
      return 'Check your team and event registration.';
    default:
      return 'Could not check instance status. Try again.';
  }
}

function shellArgument(value: string) {
  return `'${value.replaceAll("'", "'\\''")}'`;
}

function InstanceConnection({ challengeId, eventId }: { challengeId: string; eventId: string }) {
  const command = [
    `kit config set-origin ${shellArgument(window.location.origin)}`,
    `kit orchestrate instance connect --event ${shellArgument(eventId)} --challenge ${shellArgument(challengeId)} < event-token.txt`
  ].join('\n');

  return (
    <Disclosure density="compact" headingLevel={4} title="Connect with kit">
      <div className="grid min-w-0 gap-2 pt-2">
        <p className="m-0 max-w-prose text-sm text-text-muted">
          Save an event API token with challenge read access in <code>event-token.txt</code>.
          Connect your client to the local address printed by kit.
        </p>
        <CodeBlock code={command} label="Connection commands" language="sh" wrap />
      </div>
    </Disclosure>
  );
}

export function ChallengeInstance({
  actions,
  active,
  challengeId,
  delivery,
  eventId
}: ChallengeInstanceProps) {
  const [snapshot, setSnapshot] = useState<{
    instance: ManagedInstance | null;
    checkedAt: number;
  }>();
  const instance = snapshot?.instance;
  const [statusError, setStatusError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [pending, setPending] = useState<'start' | 'stop' | null>(null);
  const [stopTarget, setStopTarget] = useState<string | null>(null);
  const [revision, setRevision] = useState(0);
  const observation = useRef<AbortController | null>(null);
  const mutation = useRef<AbortController | null>(null);
  const statusRef = useRef<HTMLDivElement>(null);
  const restoreStatusFocus = useRef(false);

  useEffect(() => {
    if (!active || !actions || !delivery || pending) return;

    const controller = new AbortController();
    observation.current = controller;
    let timer: number | undefined;
    let reading = false;
    const canObserve = () => !controller.signal.aborted && !mutation.current;
    async function read() {
      if (!actions || reading || document.hidden || !canObserve()) return;
      reading = true;
      window.clearTimeout(timer);
      try {
        const signal = AbortSignal.any([controller.signal, AbortSignal.timeout(8000)]);
        const result = await actions.read(challengeId, signal);
        if (!canObserve()) return;
        if (result.ok) {
          setSnapshot({ instance: result.instance, checkedAt: Date.now() });
          setStatusError(null);
        } else {
          setStatusError(statusMessage(result.status));
        }
      } catch {
        if (canObserve()) setStatusError(statusMessage(0));
      } finally {
        reading = false;
        if (!controller.signal.aborted) timer = window.setTimeout(() => void read(), 6000);
      }
    }
    const resume = () => void read();
    void read();
    document.addEventListener('visibilitychange', resume);
    return () => {
      controller.abort();
      if (observation.current === controller) observation.current = null;
      window.clearTimeout(timer);
      document.removeEventListener('visibilitychange', resume);
    };
  }, [actions, active, challengeId, delivery, pending, revision]);

  useEffect(() => () => mutation.current?.abort(), []);
  useEffect(() => {
    if (!restoreStatusFocus.current) return;
    restoreStatusFocus.current = false;
    if (active) statusRef.current?.focus({ preventScroll: true });
  }, [active, snapshot, pending]);

  async function change(
    operation: 'start' | 'stop',
    request: (signal: AbortSignal) => Promise<InstanceResult>,
    trigger?: Element
  ) {
    if (mutation.current) return;
    const controller = new AbortController();
    mutation.current = controller;
    observation.current?.abort();
    setPending(operation);
    setActionError(null);
    try {
      const result = await request(
        AbortSignal.any([controller.signal, AbortSignal.timeout(10000)])
      );
      if (controller.signal.aborted) return;
      if (!result.ok) {
        if (operation === 'start' && result.status === 429) {
          setActionError('All instance slots are in use. Try starting again shortly.');
        } else if (operation === 'start' && result.status === 409) {
          setActionError(
            'This instance can’t start right now. Try again when the challenge is open.'
          );
        } else if (operation === 'stop' && result.status === 409) {
          setActionError(
            'This lease can no longer be stopped. Close the dialog to check the current instance.'
          );
        } else {
          setActionError(
            result.status === 401 || result.status === 403
              ? statusMessage(result.status)
              : `Could not ${operation} the instance. Check its status and try again.`
          );
        }
        return;
      }
      const focus = document.activeElement;
      restoreStatusFocus.current =
        focus === document.body ||
        focus === trigger ||
        Boolean(focus?.closest('[role=alertdialog]'));
      setSnapshot({ instance: result.instance, checkedAt: Date.now() });
      setStatusError(null);
      setStopTarget(null);
    } catch {
      if (!controller.signal.aborted)
        setActionError(
          `Could not confirm the ${operation} request. Check the current instance before trying again.`
        );
    } finally {
      mutation.current = null;
      if (!controller.signal.aborted) {
        setPending(null);
        setRevision((value) => value + 1);
      }
    }
  }

  if (!actions || !delivery) {
    return <Alert title="No instance release is available" tone="info" />;
  }

  const shared = instance?.shared ?? delivery === 'shared';
  const state = instance?.state;
  const expiry = instance?.expires_at;
  const expired =
    expiry != null && Date.parse(expiry) <= (snapshot?.checkedAt ?? 0) && state === 'ready';
  const status = statusError
    ? { label: instance ? 'Status unconfirmed' : 'Status unavailable', tone: 'warning' as const }
    : expired
      ? { label: 'Expired', tone: 'neutral' as const }
      : state
        ? states[state]
        : undefined;
  const label =
    status?.label ??
    (instance === undefined ? 'Checking status' : shared ? 'Waiting for host' : 'Not started');
  const start = actions.start;
  const stop = actions.stop;
  const canStart =
    !statusError &&
    instance !== undefined &&
    delivery === 'on_demand' &&
    (instance === null || instance.shared || state === 'failed' || state === 'deleted');
  const canStop =
    !statusError &&
    instance &&
    !shared &&
    !['stopping', 'failed', 'deleted'].includes(instance.state);
  const ready = !statusError && !expired && state === 'ready';
  const canOpenInBrowser =
    ready &&
    instance?.connection &&
    typeof instance.connection === 'object' &&
    'browser_base' in instance.connection &&
    typeof instance.connection.browser_base === 'string';

  return (
    <section aria-labelledby="challenge-instance-title" className="grid min-w-0 gap-2">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h3 className="m-0 text-base font-semibold text-text" id="challenge-instance-title">
          {shared ? 'Shared instance' : 'Challenge instance'}
        </h3>
        <div ref={statusRef} role="status" tabIndex={-1}>
          <StatusIndicator label={label} tone={status?.tone ?? 'neutral'} />
        </div>
      </div>
      {statusError ? (
        <Alert
          actions={
            <Button onPress={() => setRevision((value) => value + 1)} size="small" tone="secondary">
              Retry
            </Button>
          }
          title={statusError}
          tone="warning"
        />
      ) : null}
      {!stopTarget && actionError ? <Alert title={actionError} tone="warning" /> : null}
      {ready && expiry ? (
        <p className="m-0 text-sm text-text-muted">
          Expires <time dateTime={expiry}>{formatSolveTimestamp(expiry)}</time>
        </p>
      ) : null}
      {canOpenInBrowser ? (
        <div>
          <Link
            href={`/challenges/open?${new URLSearchParams({ event: eventId, challenge: challengeId })}`}
            rel="noopener"
            target="_blank"
          >
            Open challenge
          </Link>
        </div>
      ) : null}
      {ready && instance?.connection ? (
        <InstanceConnection challengeId={challengeId} eventId={eventId} />
      ) : ready ? (
        <p className="m-0 text-sm text-text-muted">Ask an organizer for the connection details.</p>
      ) : null}
      {canStart && start ? (
        <div>
          <Button
            isLoading={pending === 'start'}
            onPress={(event) =>
              void change('start', (signal) => start(challengeId, signal), event.target)
            }
            tone="secondary"
          >
            Start instance
          </Button>
        </div>
      ) : null}
      {(canStop || stopTarget) && stop ? (
        <div>
          <DialogTrigger
            isOpen={stopTarget !== null}
            onOpenChange={(open) => {
              if (pending) return;
              setActionError(null);
              setStopTarget(open ? (instance?.id ?? null) : null);
            }}
          >
            <Button size="small" tone="quiet-danger">
              Stop instance
            </Button>
            <AlertDialog
              actions={
                <>
                  <Button autoFocus isDisabled={pending !== null} slot="close" tone="quiet">
                    Keep instance
                  </Button>
                  <Button
                    isLoading={pending === 'stop'}
                    onPress={() => {
                      if (stopTarget)
                        void change('stop', (signal) => stop(challengeId, stopTarget, signal));
                    }}
                    tone="danger"
                  >
                    Stop instance
                  </Button>
                </>
              }
              description="This ends access for you and any teammates using the instance. The host deletes its data."
              title="Stop instance?"
            >
              {actionError ? <Alert title={actionError} tone="warning" /> : null}
            </AlertDialog>
          </DialogTrigger>
        </div>
      ) : null}
    </section>
  );
}
