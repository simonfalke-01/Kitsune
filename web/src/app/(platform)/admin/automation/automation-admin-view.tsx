'use client';

import { useState } from 'react';
import { Controller, useForm } from 'react-hook-form';
import { z } from 'zod';

import { useSession } from '../../../session-context';
import {
  Alert,
  Badge,
  Button,
  CodeBlock,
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
  TextField,
  showToast
} from '@/components/ui';
import {
  dryRunAutomation,
  validateAutomationGraph,
  type AutomationNode,
  type AutomationRunStatus,
  type AutomationRunStep
} from '@/lib/automation';
import { PageHeader } from '@/components/layout/page-header';

const nodeSchema = z.object({
  kind: z.enum(['trigger', 'condition', 'action']),
  label: z.string().trim().min(1, 'Enter a node label.'),
  value: z.string().trim().min(1, 'Enter a typed value.')
});

type NodeValues = z.infer<typeof nodeSchema>;

const kindOptions = [
  {
    id: 'trigger',
    label: 'Trigger'
  },
  {
    id: 'condition',
    label: 'Condition'
  },
  {
    id: 'action',
    label: 'Action'
  }
] as const;

function AddNodeForm({ onAdd }: { onAdd: (node: Omit<AutomationNode, 'id'>) => void }) {
  const [error, setError] = useState<string | null>(null);
  const {
    control,
    handleSubmit,
    reset,
    formState: { errors }
  } = useForm<NodeValues>({
    defaultValues: {
      kind: 'trigger',
      label: '',
      value: ''
    }
  });

  const submit = handleSubmit((values) => {
    const parsed = nodeSchema.safeParse(values);

    if (!parsed.success) {
      setError('Enter a label and typed value.');
      return;
    }

    setError(null);
    onAdd(parsed.data);
    reset();
  });

  return (
    <Form
      onSubmit={(event) => {
        void submit(event);
      }}
      validationBehavior="aria"
    >
      <Controller
        control={control}
        name="kind"
        render={({ field }) => (
          <Select
            label="Node type"
            onSelectionChange={(key) => {
              field.onChange(String(key));
            }}
            options={kindOptions}
            selectedKey={field.value}
          />
        )}
      />
      <Controller
        control={control}
        name="label"
        render={({ field }) => (
          <TextField
            autoFocus
            errorMessage={errors.label?.message}
            isInvalid={Boolean(errors.label)}
            isRequired
            label="Label"
            name={field.name}
            onBlur={field.onBlur}
            onChange={field.onChange}
            value={field.value}
          />
        )}
      />
      <Controller
        control={control}
        name="value"
        render={({ field }) => (
          <TextField
            description="Examples: challenge.solved, challenge, webhook.send"
            errorMessage={errors.value?.message}
            isInvalid={Boolean(errors.value)}
            isRequired
            label="Typed value"
            name={field.name}
            onBlur={field.onBlur}
            onChange={field.onChange}
            value={field.value}
          />
        )}
      />
      {error ? <Alert title={error} tone="danger" /> : null}
      <Button type="submit">Add node</Button>
    </Form>
  );
}

function statusFor(nodeId: string, trace: AutomationRunStep[]): AutomationRunStatus | null {
  return trace.find((step) => step.nodeId === nodeId)?.status ?? null;
}

export function AutomationAdminView() {
  const { can } = useSession();
  const [nodes, setNodes] = useState<AutomationNode[]>([]);
  const [eventKind, setEventKind] = useState('challenge.solved');
  const [errors, setErrors] = useState<string[]>([]);
  const [trace, setTrace] = useState<AutomationRunStep[]>([]);
  const [addOpen, setAddOpen] = useState(false);
  const [showJson, setShowJson] = useState(false);

  const addNode = (node: Omit<AutomationNode, 'id'>) => {
    setNodes((current) => [
      ...current,
      {
        ...node,
        id: `node-${current.length + 1}-${Date.now()}`
      }
    ]);
    setErrors([]);
    setTrace([]);
    setAddOpen(false);
  };

  const moveNode = (index: number, direction: -1 | 1) => {
    const target = index + direction;

    if (target < 0 || target >= nodes.length) {
      return;
    }

    setNodes((current) => {
      const next = [...current];
      const [node] = next.splice(index, 1);

      if (!node) {
        return current;
      }

      next.splice(target, 0, node);
      return next;
    });
    setErrors([]);
    setTrace([]);
  };

  const removeNode = (nodeId: string) => {
    setNodes((current) => current.filter((node) => node.id !== nodeId));
    setErrors([]);
    setTrace([]);
  };

  const dryRun = () => {
    const validationErrors = validateAutomationGraph(nodes);
    setErrors(validationErrors);

    if (validationErrors.length > 0) {
      setTrace([]);
      return;
    }

    setTrace(dryRunAutomation(nodes, eventKind));
    showToast({
      title: 'Dry run complete',
      tone: 'success'
    });
  };

  if (!can('automation_manage')) {
    return <Alert title="Automation is unavailable for this account." tone="danger" />;
  }

  const edgeCount = Math.max(0, nodes.length - 1);

  return (
    <div className="grid gap-8">
      <PageHeader
        actions={
          <DialogTrigger isOpen={addOpen} onOpenChange={setAddOpen}>
            <Button>Add node</Button>
            <Dialog title="Add automation node">
              <AddNodeForm onAdd={addNode} />
            </Dialog>
          </DialogTrigger>
        }
        meta={
          <>
            <span className="tabular-nums">
              {nodes.length} {nodes.length === 1 ? 'node' : 'nodes'}
            </span>
            <span className="tabular-nums">
              {edgeCount} {edgeCount === 1 ? 'edge' : 'edges'}
            </span>
          </>
        }
        title="Automation"
      />

      <div className="flex flex-wrap items-center gap-2">
        <TextField
          className="w-full sm:w-64"
          label="Dry-run event"
          labelHidden
          onChange={setEventKind}
          placeholder="Dry-run event kind"
          value={eventKind}
        />
        {nodes.length > 0 ? (
          <>
            <Button onPress={dryRun} tone="secondary">
              Dry run
            </Button>
            <Button
              onPress={() => {
                setShowJson((value) => !value);
              }}
              tone="quiet"
            >
              {showJson ? 'Hide JSON' : 'Review JSON'}
            </Button>
          </>
        ) : null}
      </div>

      {errors.length > 0 ? (
        <Alert
          description={
            <ul className="m-0 grid gap-1 pl-4">
              {errors.map((error) => (
                <li key={error}>{error}</li>
              ))}
            </ul>
          }
          title="The graph is not runnable."
          tone="danger"
        />
      ) : null}

      {nodes.length === 0 ? (
        <EmptyState description="Start with a trigger node." title="No automation nodes" />
      ) : (
        <Table aria-label="Automation graph">
          <TableHeader>
            <TableColumn className="text-right">#</TableColumn>
            <TableColumn isRowHeader>Node</TableColumn>
            <TableColumn>Kind</TableColumn>
            <TableColumn>Run</TableColumn>
            <TableColumn className="w-0">
              <span className="sr-only">Actions</span>
            </TableColumn>
          </TableHeader>
          <TableBody emptyState="No automation nodes.">
            {nodes.map((node, index) => {
              const status = statusFor(node.id, trace);

              return (
                <TableRow appearance="static" id={node.id} key={node.id}>
                  <TableCell className="text-right text-text-muted">{index + 1}</TableCell>
                  <TableCell>
                    <span className="grid gap-1">
                      <span className="font-medium text-text">{node.label}</span>
                      <span className="font-mono text-xs text-text-muted">{node.value}</span>
                    </span>
                  </TableCell>
                  <TableCell>{node.kind}</TableCell>
                  <TableCell>
                    {status ? (
                      status === 'skipped' ? (
                        <Badge tone="warning">skipped</Badge>
                      ) : (
                        status
                      )
                    ) : (
                      <span className="text-text-muted">Not run</span>
                    )}
                  </TableCell>
                  <TableCell>
                    <div className="flex justify-end gap-1 whitespace-nowrap">
                      {index > 0 ? (
                        <Button
                          aria-label={`Move ${node.label} up`}
                          onPress={() => {
                            moveNode(index, -1);
                          }}
                          size="small"
                          tone="quiet"
                        >
                          Up
                        </Button>
                      ) : null}
                      {index < nodes.length - 1 ? (
                        <Button
                          aria-label={`Move ${node.label} down`}
                          onPress={() => {
                            moveNode(index, 1);
                          }}
                          size="small"
                          tone="quiet"
                        >
                          Down
                        </Button>
                      ) : null}
                      <Button
                        aria-label={`Remove ${node.label}`}
                        onPress={() => {
                          removeNode(node.id);
                        }}
                        size="small"
                        tone="quiet-danger"
                      >
                        Remove
                      </Button>
                    </div>
                  </TableCell>
                </TableRow>
              );
            })}
          </TableBody>
        </Table>
      )}

      {showJson && nodes.length > 0 ? (
        <CodeBlock
          code={JSON.stringify(
            {
              edges: nodes.slice(1).map((node, index) => ({
                from: nodes[index]?.id,
                to: node.id
              })),
              nodes
            },
            null,
            2
          )}
          label="Automation graph"
          language="json"
        />
      ) : null}
    </div>
  );
}
