'use client';

import { useEffect, useState } from 'react';

import {
  Alert,
  Button,
  Checkbox,
  Dialog,
  DialogTrigger,
  EmptyState,
  Skeleton,
  StatusIndicator,
  showToast
} from '@/components/ui';
import { api, errorMessage } from '@/lib/api/client';
import type { components } from '@/lib/api/schema';

import { useSession } from '../../../session-context';

type Source = components['schemas']['GitChallengeSourcePreview'];
type Preview = components['schemas']['GitChallengePreview'];

const statuses = {
  new: { label: 'New', tone: 'accent' },
  imported: { label: 'Imported', tone: 'neutral' },
  ready_to_publish: { label: 'Ready to publish', tone: 'success' },
  blocked: { label: 'Blocked', tone: 'warning' }
} as const;

const deliveryLabels: Record<string, string> = {
  content: 'Content',
  external: 'External service',
  shared: 'Shared workload',
  on_demand: 'On demand'
};
const providerLabels: Record<string, string> = {
  docker: 'Docker',
  podman: 'Podman',
  kubernetes: 'Kubernetes',
  nomad: 'Nomad'
};

function PreviewRow({ challenge }: { challenge: Preview }) {
  const status = statuses[challenge.status];
  return (
    <li className="grid min-w-0 gap-2 py-3 sm:grid-cols-2 sm:gap-4">
      <div className="min-w-0">
        <p className="m-0 text-sm font-semibold wrap-anywhere">{challenge.name}</p>
        <p className="m-0 text-xs text-text-muted wrap-anywhere">{challenge.manifest}</p>
      </div>
      <div className="min-w-0 sm:text-right">
        <StatusIndicator label={status.label} tone={status.tone} />
        <p className="m-0 text-xs text-text-muted wrap-anywhere">
          {deliveryLabels[challenge.delivery]}
          {challenge.provider ? ` / ${providerLabels[challenge.provider]}` : ''}
        </p>
      </div>
      {challenge.problem ? (
        <p className="m-0 text-sm text-warning-text wrap-anywhere sm:col-span-2">
          {challenge.problem}
        </p>
      ) : null}
    </li>
  );
}

export function ChallengeImportDialog({
  eventId,
  onImported
}: {
  eventId: string;
  onImported: () => Promise<void>;
}) {
  const { session } = useSession();
  const [isOpen, setIsOpen] = useState(false);
  const [source, setSource] = useState<Source | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [isConfigured, setIsConfigured] = useState(true);
  const [request, setRequest] = useState(0);
  const [publish, setPublish] = useState(false);
  const [isImporting, setIsImporting] = useState(false);
  const pending = isOpen && source === null && error === null && isConfigured;
  const newCount = source?.challenges.filter(({ status }) => status === 'new').length ?? 0;
  const readyCount =
    source?.challenges.filter(({ status }) => status === 'ready_to_publish').length ?? 0;
  const onlyDrafts = newCount === 0 && readyCount > 0;
  const blocked = source?.challenges.some(({ status }) => status === 'blocked') ?? false;
  const files = source?.challenges.some(
    ({ attachment_count, status }) => attachment_count > 0 && status === 'new'
  );

  useEffect(() => {
    if (!isOpen) return;
    const controller = new AbortController();
    void api
      .GET('/api/v1/events/{event_id}/challenge-import', {
        params: { path: { event_id: eventId } },
        signal: controller.signal
      })
      .then((result) => {
        if (controller.signal.aborted) return;
        if (result.data) {
          setSource(result.data);
        } else if (result.response.status === 404) {
          setIsConfigured(false);
        } else {
          setError(errorMessage(result.error, 'Git source could not be checked.'));
        }
      })
      .catch(() => {
        if (!controller.signal.aborted)
          setError('Git source could not be checked. Check your connection and retry.');
      });
    return () => controller.abort();
  }, [eventId, isOpen, request]);

  function refresh() {
    setSource(null);
    setError(null);
    setIsConfigured(true);
    setRequest((value) => value + 1);
  }

  async function applyPreview() {
    if (!source || !session?.csrf_token) return;
    setIsImporting(true);
    setError(null);
    try {
      const result = await api.POST('/api/v1/events/{event_id}/challenge-import', {
        params: { path: { event_id: eventId } },
        headers: { 'x-csrf-token': session.csrf_token },
        body: { commit: source.commit, publish: onlyDrafts || publish }
      });
      if (!result.data) {
        if (result.response.status === 409) setSource(null);
        setError(errorMessage(result.error, 'Challenges could not be imported.'));
        return;
      }
      const { imported, published_drafts: published } = result.data;
      if (onlyDrafts && published === 0) {
        setSource(null);
        setError('No drafts were published. Refresh the preview to check the current release.');
        return;
      }
      const changes = [];
      if (imported > 0)
        changes.push(`${imported} ${imported === 1 ? 'challenge' : 'challenges'} imported`);
      if (published > 0)
        changes.push(`${published} ${published === 1 ? 'draft' : 'drafts'} published`);
      showToast({
        title: changes.join(', ') || 'Challenges already imported',
        tone: 'success'
      });
      setIsOpen(false);
      await onImported();
    } catch {
      setError('The update could not be confirmed. Refresh the Git preview and retry.');
    } finally {
      setIsImporting(false);
    }
  }

  const action = onlyDrafts
    ? `Publish ${readyCount} ${readyCount === 1 ? 'draft' : 'drafts'}`
    : publish && readyCount > 0
      ? 'Import and publish'
      : `Import ${newCount} ${newCount === 1 ? 'challenge' : 'challenges'}`;

  return (
    <DialogTrigger
      isOpen={isOpen}
      onOpenChange={(open) => {
        if (isImporting) return;
        if (open) {
          setSource(null);
          setError(null);
          setIsConfigured(true);
          setPublish(false);
        }
        setIsOpen(open);
      }}
    >
      <Button tone="secondary">Import from Git</Button>
      <Dialog
        actions={
          source && (newCount > 0 || onlyDrafts) ? (
            <Button
              isDisabled={blocked || !session?.csrf_token}
              isLoading={isImporting}
              onPress={() => {
                void applyPreview();
              }}
            >
              {action}
            </Button>
          ) : undefined
        }
        size="wide"
        title="Import from Git"
      >
        <div aria-busy={pending || isImporting} className="grid min-w-0 gap-4">
          {pending ? (
            <div aria-label="Checking Git source" className="grid gap-3" role="status">
              <Skeleton className="h-12 w-full" />
              <Skeleton className="h-12 w-full" />
            </div>
          ) : null}
          {error ? (
            <Alert
              actions={
                <Button onPress={refresh} tone="secondary">
                  Refresh preview
                </Button>
              }
              className="wrap-anywhere"
              title={error}
              tone="danger"
            />
          ) : null}
          {!isConfigured ? (
            <EmptyState
              title="Git source is unset"
              description="Ask a platform operator to configure a repository and branch for this event."
            />
          ) : null}
          {source ? (
            <>
              <div className="flex min-w-0 flex-wrap items-center justify-between gap-3">
                <p className="m-0 min-w-0 text-sm text-text-muted wrap-anywhere">
                  {source.branch}{' '}
                  <code className="font-mono text-xs" title={source.commit}>
                    {source.commit.slice(0, 12)}
                  </code>
                </p>
                {!error ? (
                  <Button isDisabled={isImporting} onPress={refresh} size="small" tone="quiet">
                    Refresh preview
                  </Button>
                ) : null}
              </div>
              {source.challenges.length === 0 ? (
                <EmptyState
                  title="No challenges in Git"
                  description="Add challenge manifests to event.yml, commit, and refresh the preview."
                />
              ) : (
                <ul
                  aria-label="Challenges in Git"
                  className="m-0 list-none divide-y divide-border-subtle border-y border-border-subtle p-0"
                >
                  {source.challenges.map((challenge) => (
                    <PreviewRow challenge={challenge} key={challenge.source_id} />
                  ))}
                </ul>
              )}
              {blocked ? (
                <p className="m-0 text-sm text-warning-text">
                  Resolve the blocked challenges before importing this revision.
                </p>
              ) : null}
              {files ? (
                <p className="m-0 text-sm text-text-muted">
                  This import brings in challenge content. Host downloads separately and link them
                  in the descriptions.
                </p>
              ) : null}
              {newCount > 0 && !blocked ? (
                <div className="grid gap-1">
                  <Checkbox isDisabled={isImporting} isSelected={publish} onChange={setPublish}>
                    {readyCount > 0
                      ? 'Publish eligible challenges and ready drafts'
                      : 'Publish eligible challenges on import'}
                  </Checkbox>
                  <p className="m-0 text-sm text-text-muted">
                    Managed workloads need a verified release for this commit. Plugin-scored
                    challenges stay in draft.
                  </p>
                </div>
              ) : null}
            </>
          ) : null}
        </div>
      </Dialog>
    </DialogTrigger>
  );
}
