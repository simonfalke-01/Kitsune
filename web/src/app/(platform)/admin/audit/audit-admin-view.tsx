'use client';

import { useState } from 'react';

import { useEvent } from '../../../event-context';
import { useSession } from '../../../session-context';
import {
  Alert,
  Button,
  Dialog,
  DialogTrigger,
  EmptyState,
  Form,
  Select,
  Table,
  TableBody,
  TableCell,
  TableColumn,
  TableHeader,
  TableRow,
  TextField
} from '@/components/ui';
import { api, type AuditEntry, type AuditPage, type AuditQuery } from '@/lib/api/client';
import { humanizeAuditAction, metadataEntries, shortIdentifier } from '@/lib/audit-format';
import { PageHeader } from '@/components/layout/page-header';

interface AuditAdminViewProps {
  initialError: string | null;
  initialPage: AuditPage | null;
}

interface AuditFilters {
  action: string;
  actorId: string;
  eventId: string;
  occurredAfter: string;
  occurredBefore: string;
  resourceType: string;
}

const initialFilters: AuditFilters = {
  action: '',
  actorId: '',
  eventId: 'all',
  occurredAfter: '',
  occurredBefore: '',
  resourceType: ''
};

function formatTimestamp(value: string): string {
  return `${new Intl.DateTimeFormat('en', {
    dateStyle: 'medium',
    timeStyle: 'medium',
    timeZone: 'UTC'
  }).format(new Date(value))} UTC`;
}

function metadataRecord(metadata: unknown): Record<string, unknown> {
  if (metadata && typeof metadata === 'object' && !Array.isArray(metadata)) {
    return metadata as Record<string, unknown>;
  }

  return {
    value: metadata
  };
}

function AuditDetails({ entry }: { entry: AuditEntry }) {
  const entries = metadataEntries(metadataRecord(entry.metadata));

  return (
    <div className="grid gap-4">
      <dl className="grid gap-3 text-sm">
        <div className="grid gap-1">
          <dt className="text-text-muted">Correlation ID</dt>
          <dd className="m-0 break-all text-text">{entry.correlation_id}</dd>
        </div>
        <div className="grid gap-1">
          <dt className="text-text-muted">Resource ID</dt>
          <dd className="m-0 break-all text-text">{entry.resource_id}</dd>
        </div>
        <div className="grid gap-1">
          <dt className="text-text-muted">Entry ID</dt>
          <dd className="m-0 break-all text-text">{entry.id}</dd>
        </div>
      </dl>
      {entries.length > 0 ? (
        <dl className="grid gap-3 rounded-lg border border-border-subtle bg-surface-sunken p-4 text-sm">
          {entries.map(([key, value]) => (
            <div className="grid gap-1" key={key}>
              <dt className="font-mono text-xs text-text-muted">{key}</dt>
              <dd className="m-0 break-all text-text">{value}</dd>
            </div>
          ))}
        </dl>
      ) : (
        <p className="m-0 text-sm text-text-muted">No structured metadata.</p>
      )}
    </div>
  );
}

export function AuditAdminView({ initialError, initialPage }: AuditAdminViewProps) {
  const { events } = useEvent();
  const { can } = useSession();
  const [entries, setEntries] = useState(initialPage?.entries ?? []);
  const [nextCursor, setNextCursor] = useState(initialPage?.next_cursor ?? null);
  const [filters, setFilters] = useState(initialFilters);
  const [appliedFilters, setAppliedFilters] = useState(initialFilters);
  const [error, setError] = useState(initialError);
  const [isLoading, setIsLoading] = useState(false);
  const eventNames = new Map(events.map((event) => [event.id, event.name]));
  const hasActiveFilters = (Object.keys(appliedFilters) as (keyof AuditFilters)[]).some(
    (key) => appliedFilters[key] !== initialFilters[key]
  );

  const load = async ({
    append,
    cursor,
    nextFilters
  }: {
    append: boolean;
    cursor?: string;
    nextFilters: AuditFilters;
  }) => {
    setIsLoading(true);
    setError(null);

    const query: AuditQuery = {
      limit: 50
    };

    if (cursor) {
      query.cursor = cursor;
    }
    if (nextFilters.action.trim()) {
      query.action = nextFilters.action.trim();
    }
    if (nextFilters.actorId.trim()) {
      query.actor_id = nextFilters.actorId.trim();
    }
    if (nextFilters.eventId !== 'all') {
      query.event_id = nextFilters.eventId;
    }
    if (nextFilters.occurredAfter) {
      query.occurred_after = new Date(nextFilters.occurredAfter).toISOString();
    }
    if (nextFilters.occurredBefore) {
      query.occurred_before = new Date(nextFilters.occurredBefore).toISOString();
    }
    if (nextFilters.resourceType.trim()) {
      query.resource_type = nextFilters.resourceType.trim();
    }

    try {
      const result = await api.GET('/api/v1/audit', {
        params: {
          query
        }
      });

      if (!result.data) {
        setError('Audit history could not be loaded.');
        return;
      }

      setEntries((current) =>
        append ? [...current, ...result.data.entries] : result.data.entries
      );
      setNextCursor(result.data.next_cursor ?? null);
      setAppliedFilters(nextFilters);
    } catch {
      setError('Audit history could not be loaded. Check your connection and retry.');
    } finally {
      setIsLoading(false);
    }
  };

  const clearFilters = () => {
    setFilters(initialFilters);
    void load({
      append: false,
      nextFilters: initialFilters
    });
  };

  if (!can('audit_read')) {
    return <Alert title="Audit history is unavailable for this account." tone="danger" />;
  }

  return (
    <div aria-busy={isLoading} className="grid gap-8">
      {error ? (
        <Alert
          actions={
            <Button
              isLoading={isLoading}
              onPress={() => {
                void load({
                  append: false,
                  nextFilters: appliedFilters
                });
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
        actions={
          <Button
            isLoading={isLoading}
            onPress={() => {
              void load({
                append: false,
                nextFilters: appliedFilters
              });
            }}
            tone="quiet"
          >
            Refresh
          </Button>
        }
        meta={
          <span className="tabular-nums">
            {entries.length} {entries.length === 1 ? 'entry' : 'entries'}
          </span>
        }
        title="Audit"
      />

      <Form
        density="compact"
        onSubmit={(event) => {
          event.preventDefault();
          void load({
            append: false,
            nextFilters: filters
          });
        }}
      >
        <div className="flex flex-wrap items-center gap-2">
          <TextField
            className="w-full sm:w-48"
            label="Action"
            labelHidden
            onChange={(value) => {
              setFilters((current) => ({
                ...current,
                action: value
              }));
            }}
            placeholder="Action"
            value={filters.action}
          />
          <TextField
            className="w-full sm:w-48"
            label="Resource type"
            labelHidden
            onChange={(value) => {
              setFilters((current) => ({
                ...current,
                resourceType: value
              }));
            }}
            placeholder="Resource type"
            value={filters.resourceType}
          />
          <TextField
            className="w-full sm:w-48"
            label="Actor ID"
            labelHidden
            onChange={(value) => {
              setFilters((current) => ({
                ...current,
                actorId: value
              }));
            }}
            placeholder="Actor ID"
            value={filters.actorId}
          />
          <Select
            aria-label="Event"
            className="w-full sm:w-48"
            label="Event"
            labelVisibility="hidden"
            onSelectionChange={(key) => {
              setFilters((current) => ({
                ...current,
                eventId: String(key)
              }));
            }}
            options={[
              {
                id: 'all',
                label: 'All events'
              },
              ...events.map((event) => ({
                id: event.id,
                label: event.name
              }))
            ]}
            selectedKey={filters.eventId}
          />
          <TextField
            className="w-full sm:w-64"
            label="Occurred after"
            onChange={(value) => {
              setFilters((current) => ({
                ...current,
                occurredAfter: value
              }));
            }}
            type="datetime-local"
            value={filters.occurredAfter}
          />
          <TextField
            className="w-full sm:w-64"
            label="Occurred before"
            onChange={(value) => {
              setFilters((current) => ({
                ...current,
                occurredBefore: value
              }));
            }}
            type="datetime-local"
            value={filters.occurredBefore}
          />
          <Button isLoading={isLoading} type="submit">
            Apply filters
          </Button>
          <Button isDisabled={isLoading} onPress={clearFilters} tone="quiet" type="button">
            Clear
          </Button>
        </div>
      </Form>

      {entries.length === 0 && !isLoading ? (
        <EmptyState
          action={
            hasActiveFilters ? (
              <Button
                isDisabled={isLoading}
                onPress={clearFilters}
                size="small"
                tone="secondary"
                type="button"
              >
                Clear filters
              </Button>
            ) : undefined
          }
          description={
            hasActiveFilters
              ? 'No entries match the current filters.'
              : 'Wait for the next audited action.'
          }
          title="No audit entries"
        />
      ) : (
        <Table aria-label="Audit history">
          <TableHeader>
            <TableColumn isRowHeader>Action</TableColumn>
            <TableColumn>Resource</TableColumn>
            <TableColumn>Actor</TableColumn>
            <TableColumn>Event</TableColumn>
            <TableColumn className="text-right">Occurred</TableColumn>
            <TableColumn className="w-0">
              <span className="sr-only">Actions</span>
            </TableColumn>
          </TableHeader>
          <TableBody emptyState="No audit entries.">
            {entries.map((entry) => (
              <TableRow appearance="static" id={entry.id} key={entry.id}>
                <TableCell>
                  <span className="grid gap-1">
                    <span className="font-medium text-text">
                      {humanizeAuditAction(entry.action)}
                    </span>
                    <span className="text-xs text-text-muted">{entry.action}</span>
                  </span>
                </TableCell>
                <TableCell>
                  <span className="grid gap-1">
                    <span>{entry.resource_type}</span>
                    <span className="text-xs text-text-muted">
                      {shortIdentifier(entry.resource_id)}
                    </span>
                  </span>
                </TableCell>
                <TableCell>{shortIdentifier(entry.actor_id)}</TableCell>
                <TableCell>
                  {entry.event_id ? (eventNames.get(entry.event_id) ?? 'Event') : 'Organization'}
                </TableCell>
                <TableCell className="text-right whitespace-nowrap text-text-muted">
                  <time dateTime={entry.occurred_at}>{formatTimestamp(entry.occurred_at)}</time>
                </TableCell>
                <TableCell>
                  <div className="flex justify-end gap-1 whitespace-nowrap">
                    <DialogTrigger>
                      <Button size="small" tone="quiet">
                        Inspect
                      </Button>
                      <Dialog
                        description={`${entry.resource_type} at ${formatTimestamp(entry.occurred_at)}`}
                        title={humanizeAuditAction(entry.action)}
                      >
                        <AuditDetails entry={entry} />
                      </Dialog>
                    </DialogTrigger>
                  </div>
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      )}

      {nextCursor ? (
        <div className="flex justify-center">
          <Button
            isLoading={isLoading}
            onPress={() => {
              void load({
                append: true,
                cursor: nextCursor,
                nextFilters: appliedFilters
              });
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
