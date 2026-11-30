'use client';

import { useState } from 'react';

import { useEvent } from '../../../event-context';
import { useSession } from '../../../session-context';
import { ChallengeEditor } from './challenge-editor';
import {
  Alert,
  Button,
  ButtonLink,
  EmptyState,
  Table,
  TableBody,
  TableCell,
  TableColumn,
  TableHeader,
  TableRow
} from '@/components/ui';
import { PageHeader } from '@/components/layout/page-header';
import { scoreLabel } from '@/lib/admin-challenges';

export function ChallengeAdminView() {
  const { challenges, error, isLoading, refreshChallenges, selectedEvent } = useEvent();
  const { can } = useSession();
  const [createOpen, setCreateOpen] = useState(false);
  const [discardRequested, setDiscardRequested] = useState(false);
  const [editorDirty, setEditorDirty] = useState(false);
  const [selectedChallengeId, setSelectedChallengeId] = useState<string | null>(
    challenges[0]?.id ?? null
  );
  const selectedChallenge =
    challenges.find((challenge) => challenge.id === selectedChallengeId) ?? challenges[0] ?? null;
  const nextPosition =
    challenges.reduce((maximum, challenge) => Math.max(maximum, challenge.position), -1) + 1;

  const requestEditorClose = () => {
    if (editorDirty) {
      setDiscardRequested(true);
      return;
    }

    setCreateOpen(false);
  };

  if (!can('challenge_manage')) {
    return (
      <Alert title="Challenge administration is unavailable for this account." tone="danger" />
    );
  }

  if (!selectedEvent) {
    return (
      <EmptyState
        description="Choose an event from the event switcher before authoring challenges."
        title="No event selected"
      />
    );
  }

  return (
    <div aria-busy={isLoading} className="grid gap-8">
      <PageHeader
        actions={
          <>
            <Button
              isLoading={isLoading}
              onPress={() => {
                void refreshChallenges();
              }}
              tone="quiet"
            >
              Refresh
            </Button>
            <Button
              onPress={() => {
                if (createOpen) {
                  requestEditorClose();
                  return;
                }

                setDiscardRequested(false);
                setEditorDirty(false);
                setCreateOpen(true);
              }}
              tone={createOpen ? 'secondary' : 'primary'}
            >
              {createOpen ? 'Return to inventory' : 'Create challenge'}
            </Button>
          </>
        }
        meta={
          <>
            <span>{selectedEvent.name}</span>
            <span className="tabular-nums">
              {challenges.length} {challenges.length === 1 ? 'challenge' : 'challenges'}
            </span>
          </>
        }
        title="Challenges"
      />

      {createOpen ? (
        <section aria-labelledby="create-challenge-heading" className="grid gap-6">
          <h2
            className="m-0 font-display text-xl font-semibold tracking-tight text-text"
            id="create-challenge-heading"
          >
            Create challenge
          </h2>
          <ChallengeEditor
            challenges={challenges}
            discardRequested={discardRequested}
            nextPosition={nextPosition}
            onDiscard={() => {
              setDiscardRequested(false);
              setEditorDirty(false);
              setCreateOpen(false);
            }}
            onDone={() => {
              setDiscardRequested(false);
              setEditorDirty(false);
              setCreateOpen(false);
            }}
            onDirtyChange={setEditorDirty}
            onKeepEditing={() => {
              setDiscardRequested(false);
            }}
            onRequestClose={requestEditorClose}
          />
        </section>
      ) : isLoading ? (
        <Alert title="Refreshing challenge inventory." tone="info" />
      ) : error ? (
        <Alert
          actions={
            <Button
              isLoading={isLoading}
              onPress={() => {
                void refreshChallenges();
              }}
              size="small"
              tone="secondary"
            >
              Retry
            </Button>
          }
          title={error}
          tone="danger"
        />
      ) : challenges.length === 0 ? (
        <EmptyState
          description="Create the first challenge for this event."
          title="No challenges"
        />
      ) : (
        <div className="grid gap-8">
          <Table
            aria-label="Challenges"
            disallowEmptySelection
            onSelectionChange={(keys) => {
              if (keys === 'all') {
                return;
              }

              const [id] = keys;

              if (typeof id === 'string') {
                setSelectedChallengeId(id);
              }
            }}
            selectedKeys={selectedChallenge ? [selectedChallenge.id] : []}
            selectionBehavior="replace"
            selectionMode="single"
          >
            <TableHeader>
              <TableColumn isRowHeader>Name</TableColumn>
              <TableColumn>Category</TableColumn>
              <TableColumn className="text-right">Points</TableColumn>
              <TableColumn>State</TableColumn>
              <TableColumn className="w-0">
                <span className="sr-only">Actions</span>
              </TableColumn>
            </TableHeader>
            <TableBody emptyState="No challenges yet">
              {challenges.map((challenge) => (
                <TableRow id={challenge.id} key={challenge.id}>
                  <TableCell>{challenge.name}</TableCell>
                  <TableCell className="text-text-muted">{challenge.category}</TableCell>
                  <TableCell className="text-right">{scoreLabel(challenge)}</TableCell>
                  <TableCell className="text-text-muted">{challenge.state}</TableCell>
                  <TableCell>
                    <div className="flex justify-end gap-1 whitespace-nowrap">
                      <ButtonLink
                        href={`/challenges?challenge=${encodeURIComponent(challenge.id)}`}
                        size="small"
                        tone="quiet"
                      >
                        Player preview
                      </ButtonLink>
                    </div>
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>

          {selectedChallenge ? (
            <section
              aria-labelledby="challenge-detail-heading"
              className="grid content-start gap-6"
            >
              <div className="grid gap-2">
                <h2
                  className="m-0 font-display text-xl font-semibold tracking-tight text-text"
                  id="challenge-detail-heading"
                >
                  {selectedChallenge.name}
                </h2>
                <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-sm text-text-muted">
                  <span>{selectedChallenge.category}</span>
                  <span className="tabular-nums">{scoreLabel(selectedChallenge)}</span>
                </div>
              </div>

              <p className="m-0 max-w-prose whitespace-pre-line text-base text-text-muted">
                {selectedChallenge.description}
              </p>

              <dl className="m-0 grid gap-4 sm:grid-cols-3">
                <div className="grid gap-1">
                  <dt className="text-xs font-semibold text-text-muted">Kind</dt>
                  <dd className="m-0 text-sm tabular-nums text-text-muted">
                    {selectedChallenge.kind.type}
                  </dd>
                </div>
                <div className="grid gap-1">
                  <dt className="text-xs font-semibold text-text-muted">Position</dt>
                  <dd className="m-0 text-sm tabular-nums text-text-muted">
                    {selectedChallenge.position}
                  </dd>
                </div>
                <div className="grid gap-1">
                  <dt className="text-xs font-semibold text-text-muted">Attempts</dt>
                  <dd className="m-0 text-sm tabular-nums text-text-muted">
                    {selectedChallenge.max_attempts ?? 'Unlimited'}
                  </dd>
                </div>
              </dl>

              {selectedChallenge.tags.length > 0 ? (
                <p className="m-0 text-sm text-text-muted">{selectedChallenge.tags.join(', ')}</p>
              ) : null}
            </section>
          ) : null}
        </div>
      )}
    </div>
  );
}
