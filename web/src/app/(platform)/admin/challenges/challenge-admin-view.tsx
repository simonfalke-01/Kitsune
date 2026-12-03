'use client';

import { useState } from 'react';

import { PageHeader } from '@/components/layout/page-header';
import {
  Alert,
  AuthoredContent,
  Button,
  ButtonLink,
  EmptyState,
  SearchField,
  Select,
  Skeleton,
  StatusIndicator,
  Table,
  TableBody,
  TableCell,
  TableColumn,
  TableHeader,
  TableRow
} from '@/components/ui';
import { eventStateLabel } from '@/lib/admin-events';
import {
  challengeKindLabels,
  challengeStateLabel,
  challengeStateLabels,
  challengeStateValues,
  scoreLabel
} from '@/lib/admin-challenges';
import type { ChallengeSummary } from '@/lib/api/client';

import { useEvent } from '../../../event-context';
import { useSession } from '../../../session-context';
import { ChallengeEditor } from './challenge-editor';
import { ChallengeImportDialog } from './challenge-import-dialog';
import { ChallengeInstances } from './challenge-instances';
import { ChallengeSyncHistory } from './challenge-sync-history';

const stateOptions = [
  { id: 'all', label: 'All states' },
  ...challengeStateValues.map((id) => ({ id, label: challengeStateLabels[id] }))
];

function ChallengeDetails({
  challenge,
  eventId
}: {
  challenge: ChallengeSummary;
  eventId: string;
}) {
  const { can } = useSession();
  return (
    <section
      aria-labelledby="challenge-detail-heading"
      className="grid min-w-0 content-start gap-6"
    >
      <div className="grid gap-3">
        <p className="m-0 text-sm text-text-muted">{challenge.category}</p>
        <h2
          className="m-0 font-display text-xl font-semibold tracking-tight wrap-anywhere"
          id="challenge-detail-heading"
        >
          {challenge.name}
        </h2>
        <div>
          <ButtonLink
            href={`/challenges?challenge=${encodeURIComponent(challenge.id)}`}
            size="small"
            tone="secondary"
          >
            Player preview
          </ButtonLink>
        </div>
      </div>
      {challenge.description ? (
        <AuthoredContent className="min-w-0 wrap-anywhere" content={challenge.description} />
      ) : null}
      <dl className="m-0 flex flex-wrap gap-x-6 gap-y-3 border-t border-border-subtle pt-4 text-sm">
        <div className="min-w-0">
          <dt className="text-text-muted">Verification</dt>
          <dd className="m-0">{challengeKindLabels[challenge.kind.type]}</dd>
        </div>
        <div>
          <dt className="text-text-muted">Attempt limit</dt>
          <dd className="m-0 tabular-nums">{challenge.max_attempts ?? 'Unlimited'}</dd>
        </div>
        <div>
          <dt className="text-text-muted">Position</dt>
          <dd className="m-0 tabular-nums">{challenge.position}</dd>
        </div>
        {challenge.tags.length > 0 ? (
          <div className="w-full min-w-0">
            <dt className="text-text-muted">Tags</dt>
            <dd className="m-0 wrap-anywhere">{challenge.tags.join(', ')}</dd>
          </div>
        ) : null}
      </dl>
      {can('instance_manage') ? (
        <ChallengeInstances
          challengeId={challenge.id}
          eventId={eventId}
          key={challenge.id}
          showUnreleased={challenge.kind.type === 'dynamic_instance'}
        />
      ) : null}
    </section>
  );
}

export function ChallengeAdminView() {
  const { selectedEvent } = useEvent();
  const { can } = useSession();

  if (!can('challenge_manage')) {
    return (
      <Alert title="Challenge administration is unavailable for this account." tone="danger" />
    );
  }

  if (!selectedEvent) {
    return (
      <EmptyState description="Choose an event from the navigation." title="No event selected" />
    );
  }

  return <EventChallengeCatalog eventId={selectedEvent.id} key={selectedEvent.id} />;
}

function EventChallengeCatalog({ eventId }: { eventId: string }) {
  const { challenges, error, isLoading, refreshChallenges, selectedEvent } = useEvent();
  const [createOpen, setCreateOpen] = useState(false);
  const [restoreCreateFocus, setRestoreCreateFocus] = useState(false);
  const [discardRequested, setDiscardRequested] = useState(false);
  const [editorDirty, setEditorDirty] = useState(false);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  const [state, setState] = useState('all');
  const [isRefreshing, setIsRefreshing] = useState(false);
  const busy = isLoading || isRefreshing;
  const search = query.trim().toLocaleLowerCase();
  const filtered = challenges.filter(
    (challenge) =>
      (state === 'all' || challenge.state === state) &&
      [challenge.name, challenge.category, ...challenge.tags].some((value) =>
        value.toLocaleLowerCase().includes(search)
      )
  );
  const selected = filtered.find((challenge) => challenge.id === selectedId) ?? filtered[0];
  const nextPosition =
    challenges.reduce((maximum, challenge) => Math.max(maximum, challenge.position), -1) + 1;

  async function refreshCatalog() {
    setIsRefreshing(true);
    try {
      await refreshChallenges();
    } finally {
      setIsRefreshing(false);
    }
  }

  function closeEditor() {
    setDiscardRequested(false);
    setEditorDirty(false);
    setRestoreCreateFocus(true);
    setCreateOpen(false);
  }

  function requestEditorClose() {
    if (editorDirty) {
      setDiscardRequested(true);
      return;
    }
    closeEditor();
  }

  return (
    <div className="grid min-w-0 gap-8">
      <PageHeader
        actions={
          createOpen ? undefined : (
            <>
              <ChallengeSyncHistory eventId={eventId} />
              <ChallengeImportDialog eventId={eventId} onImported={refreshCatalog} />
              <Button
                autoFocus={restoreCreateFocus}
                onPress={() => {
                  setRestoreCreateFocus(false);
                  setCreateOpen(true);
                }}
              >
                Create challenge
              </Button>
            </>
          )
        }
        meta={
          selectedEvent ? (
            <>
              <span className="wrap-anywhere">{selectedEvent.name}</span>
              <StatusIndicator
                label={eventStateLabel(selectedEvent.state)}
                tone={selectedEvent.state === 'live' ? 'success' : 'neutral'}
              />
            </>
          ) : null
        }
        title={createOpen ? 'Create challenge' : 'Challenges'}
      />

      {createOpen ? (
        <section aria-label="Challenge editor" className="min-w-0 max-w-detail">
          <ChallengeEditor
            challenges={challenges}
            discardRequested={discardRequested}
            nextPosition={nextPosition}
            onDiscard={closeEditor}
            onDone={closeEditor}
            onDirtyChange={setEditorDirty}
            onKeepEditing={() => setDiscardRequested(false)}
            onRequestClose={requestEditorClose}
          />
        </section>
      ) : (
        <div aria-busy={busy} className="grid min-w-0 gap-6">
          <div className="flex flex-wrap items-end gap-3">
            <SearchField
              className="min-w-0 flex-1"
              label="Find challenges"
              labelHidden
              onChange={setQuery}
              placeholder="Name, category, or tag"
              value={query}
            />
            <Select
              label="Challenge state"
              labelVisibility="hidden"
              onSelectionChange={(key) => setState(String(key))}
              options={stateOptions}
              selectedKey={state}
            />
            <Button
              isLoading={busy}
              onPress={() => {
                void refreshCatalog();
              }}
              tone="quiet"
            >
              Refresh
            </Button>
          </div>
          {error ? <Alert title={error} tone="danger" /> : null}
          {busy && challenges.length === 0 ? (
            <div aria-label="Loading challenges" className="grid gap-3" role="status">
              <Skeleton className="h-12 w-full" />
              <Skeleton className="h-12 w-full" />
            </div>
          ) : challenges.length === 0 ? (
            error ? null : (
              <EmptyState
                title="No challenges"
                description="Create a challenge or import one from Git."
              />
            )
          ) : filtered.length === 0 ? (
            <EmptyState
              action={
                <Button
                  onPress={() => {
                    setQuery('');
                    setState('all');
                  }}
                  tone="secondary"
                >
                  Clear filters
                </Button>
              }
              title="No matching challenges"
            />
          ) : (
            <div className="grid min-w-0 items-start gap-8 xl:grid-cols-2 xl:gap-12">
              <Table
                aria-label="Challenge catalog"
                className="table-fixed"
                disallowEmptySelection
                onSelectionChange={(keys) => {
                  if (keys === 'all') return;
                  const [id] = keys;
                  if (typeof id === 'string') setSelectedId(id);
                }}
                selectedKeys={selected ? [selected.id] : []}
                selectionBehavior="replace"
                selectionMode="single"
                wrapperClassName="max-h-challenge-catalog overflow-y-auto"
                wrapperLabel="Scroll challenge catalog"
              >
                <TableHeader className="sticky top-0 z-sticky">
                  <TableColumn isRowHeader>Challenge</TableColumn>
                  <TableColumn className="w-24 text-right">Points</TableColumn>
                  <TableColumn className="w-24">State</TableColumn>
                </TableHeader>
                <TableBody>
                  {filtered.map((challenge) => (
                    <TableRow id={challenge.id} key={challenge.id} textValue={challenge.name}>
                      <TableCell className="wrap-anywhere">
                        <span className="block font-medium">{challenge.name}</span>
                        <span className="block text-xs text-text-muted">{challenge.category}</span>
                      </TableCell>
                      <TableCell className="text-right text-text-muted wrap-anywhere">
                        {scoreLabel(challenge)}
                      </TableCell>
                      <TableCell className="text-xs text-text-muted">
                        {challengeStateLabel(challenge.state)}
                      </TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
              {selected ? <ChallengeDetails challenge={selected} eventId={eventId} /> : null}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
