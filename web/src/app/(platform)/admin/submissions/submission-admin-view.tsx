'use client';

import { useSearchParams } from 'next/navigation';
import { useMemo, useState } from 'react';

import { useEvent } from '../../../event-context';
import { useSession } from '../../../session-context';
import {
  Alert,
  Badge,
  Button,
  Dialog,
  DialogTrigger,
  EmptyState,
  Link,
  SearchField,
  Select,
  Table,
  TableBody,
  TableCell,
  TableColumn,
  TableHeader,
  TableRow
} from '@/components/ui';
import { PageHeader } from '@/components/layout/page-header';
import { api, type AuditEntry, type AuditPage, type AuditQuery } from '@/lib/api/client';
import { metadataEntries, shortIdentifier } from '@/lib/audit-format';
import { competitorKindLabel, competitorProfileHref } from '@/lib/competitors';

interface SubmissionAdminViewProps {
  initialError: string | null;
  initialPage: AuditPage | null;
}

interface SubmissionProjection {
  accepted: boolean | null;
  challengeId: string;
  competitorId: string | null;
  competitorKind: 'team' | 'user' | null;
  outcome: string;
}

function record(value: unknown): Record<string, unknown> | null {
  return value && typeof value === 'object' && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function submissionProjection(entry: AuditEntry): SubmissionProjection {
  const metadata = record(entry.metadata);
  const data = record(metadata?.data) ?? metadata;
  const competitor = record(data?.competitor);
  const kind = competitor?.kind;
  const outcome = typeof data?.outcome === 'string' ? data.outcome : '';
  const accepted = typeof data?.accepted === 'boolean' ? data.accepted : null;

  return {
    accepted,
    challengeId: typeof data?.challenge_id === 'string' ? data.challenge_id : entry.resource_id,
    competitorId: typeof competitor?.id === 'string' ? competitor.id : (entry.actor_id ?? null),
    competitorKind: kind === 'team' || kind === 'user' ? kind : null,
    outcome:
      entry.action === 'submission.review'
        ? accepted
          ? 'correct'
          : 'discarded'
        : outcome || 'recorded'
  };
}

function formatTimestamp(value: string): string {
  return `${new Intl.DateTimeFormat('en', {
    dateStyle: 'medium',
    timeStyle: 'medium',
    timeZone: 'UTC'
  }).format(new Date(value))} UTC`;
}

function ResultCell({ outcome }: { outcome: string }) {
  if (outcome === 'correct') {
    return <Badge tone="success">{outcome}</Badge>;
  }

  if (outcome === 'incorrect' || outcome === 'discarded') {
    return <Badge tone="danger">{outcome}</Badge>;
  }

  if (outcome === 'pending') {
    return <Badge tone="warning">{outcome}</Badge>;
  }

  return <>{outcome}</>;
}

function SubmissionDetails({ entry }: { entry: AuditEntry }) {
  const projection = submissionProjection(entry);
  const entries = metadataEntries(record(entry.metadata) ?? {});

  return (
    <div className="grid gap-4">
      <dl className="m-0 grid gap-3 text-sm sm:grid-cols-2">
        <div className="grid gap-1">
          <dt className="text-text-muted">Submission</dt>
          <dd className="m-0 break-all font-mono text-xs text-text">{entry.resource_id}</dd>
        </div>
        <div className="grid gap-1">
          <dt className="text-text-muted">Challenge</dt>
          <dd className="m-0 break-all font-mono text-xs text-text">{projection.challengeId}</dd>
        </div>
        <div className="grid gap-1">
          <dt className="text-text-muted">Correlation</dt>
          <dd className="m-0 break-all font-mono text-xs text-text">{entry.correlation_id}</dd>
        </div>
        <div className="grid gap-1">
          <dt className="text-text-muted">Network address</dt>
          <dd className="m-0 text-text-muted">Not included in the audit projection</dd>
        </div>
      </dl>
      {entries.length > 0 ? (
        <dl className="m-0 grid gap-3 rounded-lg border border-border-subtle bg-surface-sunken p-4 text-sm">
          {entries.map(([key, value]) => (
            <div className="grid gap-1" key={key}>
              <dt className="font-mono text-xs text-text-muted">{key}</dt>
              <dd className="m-0 break-all text-text">{value}</dd>
            </div>
          ))}
        </dl>
      ) : null}
    </div>
  );
}

export function SubmissionAdminView({ initialError, initialPage }: SubmissionAdminViewProps) {
  const { challenges, events, selectedEvent } = useEvent();
  const { can } = useSession();
  const searchParams = useSearchParams();
  const initialKind = searchParams.get('kind');
  const [entries, setEntries] = useState(initialPage?.entries ?? []);
  const [nextCursor, setNextCursor] = useState(initialPage?.next_cursor ?? null);
  const [error, setError] = useState(initialError);
  const [isLoading, setIsLoading] = useState(false);
  const [query, setQuery] = useState(searchParams.get('search') ?? '');
  const [outcome, setOutcome] = useState('all');
  const [competitorKind, setCompetitorKind] = useState(
    initialKind === 'team' || initialKind === 'user' ? initialKind : 'all'
  );
  const challengeNames = useMemo(
    () => new Map(challenges.map((challenge) => [challenge.id, challenge.name])),
    [challenges]
  );
  const eventNames = new Map(events.map((event) => [event.id, event.name]));
  const filteredEntries = useMemo(() => {
    const normalizedQuery = query.trim().toLocaleLowerCase();

    return entries.filter((entry) => {
      const projection = submissionProjection(entry);
      const challengeName = challengeNames.get(projection.challengeId) ?? '';
      const matchesEvent = !selectedEvent || entry.event_id === selectedEvent.id;
      const matchesOutcome = outcome === 'all' || projection.outcome === outcome;
      const matchesKind = competitorKind === 'all' || projection.competitorKind === competitorKind;
      const matchesQuery =
        !normalizedQuery ||
        [
          challengeName,
          projection.challengeId,
          projection.competitorId ?? '',
          entry.resource_id,
          projection.outcome
        ].some((value) => value.toLocaleLowerCase().includes(normalizedQuery));

      return matchesEvent && matchesOutcome && matchesKind && matchesQuery;
    });
  }, [challengeNames, competitorKind, entries, outcome, query, selectedEvent]);

  async function load(append: boolean, cursor?: string) {
    setIsLoading(true);
    setError(null);

    const apiQuery: AuditQuery = {
      limit: 50,
      resource_type: 'submission'
    };

    if (cursor) {
      apiQuery.cursor = cursor;
    }

    if (selectedEvent) {
      apiQuery.event_id = selectedEvent.id;
    }

    try {
      const result = await api.GET('/api/v1/audit', {
        params: {
          query: apiQuery
        }
      });

      if (!result.data) {
        setError('Submission history could not be loaded.');
        return;
      }

      setEntries((current) =>
        append ? [...current, ...result.data.entries] : result.data.entries
      );
      setNextCursor(result.data.next_cursor ?? null);
    } catch {
      setError('Submission history could not be loaded. Check your connection and retry.');
    } finally {
      setIsLoading(false);
    }
  }

  function clearFilters() {
    setQuery('');
    setOutcome('all');
    setCompetitorKind('all');
  }

  if (!can('audit_read')) {
    return <Alert title="Submission history is unavailable for this account." tone="danger" />;
  }

  return (
    <div aria-busy={isLoading} className="grid gap-6">
      {error ? (
        <Alert
          actions={
            <Button
              isLoading={isLoading}
              onPress={() => {
                void load(false);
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
      ) : null}

      <PageHeader
        meta={
          <>
            <span className="tabular-nums">
              {filteredEntries.length === entries.length
                ? `${entries.length} shown`
                : `${filteredEntries.length} of ${entries.length} shown`}
            </span>
            {selectedEvent ? <span>{selectedEvent.name}</span> : null}
          </>
        }
        title="Submissions"
      />

      <div className="flex flex-wrap items-center gap-2">
        <SearchField
          className="w-full sm:w-64"
          label="Find submission"
          labelHidden
          onChange={setQuery}
          placeholder="Challenge, competitor, or submission"
          value={query}
        />
        <Select
          aria-label="Result"
          className="min-w-menu"
          label="Result"
          labelVisibility="hidden"
          onSelectionChange={(key) => {
            setOutcome(String(key));
          }}
          options={[
            {
              id: 'all',
              label: 'All results'
            },
            {
              id: 'correct',
              label: 'Correct'
            },
            {
              id: 'incorrect',
              label: 'Incorrect'
            },
            {
              id: 'pending',
              label: 'Pending'
            },
            {
              id: 'discarded',
              label: 'Discarded'
            },
            {
              id: 'recorded',
              label: 'Recorded'
            }
          ]}
          selectedKey={outcome}
        />
        <Select
          aria-label="Competitor"
          className="min-w-menu"
          label="Competitor"
          labelVisibility="hidden"
          onSelectionChange={(key) => {
            setCompetitorKind(String(key));
          }}
          options={[
            {
              id: 'all',
              label: 'Teams and individuals'
            },
            {
              id: 'team',
              label: 'Teams'
            },
            {
              id: 'user',
              label: 'Individuals'
            }
          ]}
          selectedKey={competitorKind}
        />
        <Button
          isLoading={isLoading}
          onPress={() => {
            void load(false);
          }}
          tone="quiet"
        >
          Refresh
        </Button>
      </div>

      {filteredEntries.length === 0 && !isLoading ? (
        entries.length === 0 ? (
          <EmptyState
            description="Submissions appear here as competitors submit flags."
            title="No submissions"
          />
        ) : (
          <EmptyState
            action={
              <Button
                onPress={() => {
                  clearFilters();
                }}
                size="small"
                tone="secondary"
              >
                Clear filters
              </Button>
            }
            description="Adjust the search or filters."
            title="No matching submissions"
          />
        )
      ) : (
        <Table aria-label="Submission history">
          <TableHeader>
            <TableColumn className="text-right tabular-nums">Time</TableColumn>
            <TableColumn isRowHeader>Challenge</TableColumn>
            <TableColumn>Competitor</TableColumn>
            <TableColumn>Kind</TableColumn>
            <TableColumn>Result</TableColumn>
            <TableColumn className="w-0">
              <span className="sr-only">Actions</span>
            </TableColumn>
          </TableHeader>
          <TableBody emptyState="No submissions.">
            {filteredEntries.map((entry) => {
              const projection = submissionProjection(entry);
              const challengeName =
                challengeNames.get(projection.challengeId) ??
                shortIdentifier(projection.challengeId);

              return (
                <TableRow appearance="static" id={entry.id} key={entry.id}>
                  <TableCell className="text-right whitespace-nowrap text-text-muted">
                    <time dateTime={entry.occurred_at}>{formatTimestamp(entry.occurred_at)}</time>
                  </TableCell>
                  <TableCell>
                    <span className="grid gap-1">
                      <span className="font-medium text-text">{challengeName}</span>
                      <span className="font-mono text-xs text-text-muted">
                        {shortIdentifier(projection.challengeId)}
                      </span>
                    </span>
                  </TableCell>
                  <TableCell>
                    {projection.competitorId && projection.competitorKind ? (
                      <Link
                        href={competitorProfileHref(
                          projection.competitorKind,
                          projection.competitorId
                        )}
                        tone="plain"
                      >
                        {shortIdentifier(projection.competitorId)}
                      </Link>
                    ) : (
                      <span className="text-text-muted">
                        {shortIdentifier(projection.competitorId)}
                      </span>
                    )}
                  </TableCell>
                  <TableCell>
                    {projection.competitorKind ? (
                      competitorKindLabel(projection.competitorKind)
                    ) : (
                      <span className="text-text-muted">Unknown</span>
                    )}
                  </TableCell>
                  <TableCell>
                    <ResultCell outcome={projection.outcome} />
                  </TableCell>
                  <TableCell>
                    <div className="flex justify-end gap-1 whitespace-nowrap">
                      <DialogTrigger>
                        <Button size="small" tone="quiet">
                          Inspect
                        </Button>
                        <Dialog
                          description={`${eventNames.get(entry.event_id ?? '') ?? 'Event'} at ${formatTimestamp(entry.occurred_at)}`}
                          title={`${challengeName} submission`}
                        >
                          <SubmissionDetails entry={entry} />
                        </Dialog>
                      </DialogTrigger>
                    </div>
                  </TableCell>
                </TableRow>
              );
            })}
          </TableBody>
        </Table>
      )}

      {nextCursor ? (
        <div className="flex justify-center">
          <Button
            isLoading={isLoading}
            onPress={() => {
              void load(true, nextCursor);
            }}
            tone="secondary"
          >
            Load more
          </Button>
        </div>
      ) : null}
    </div>
  );
}
