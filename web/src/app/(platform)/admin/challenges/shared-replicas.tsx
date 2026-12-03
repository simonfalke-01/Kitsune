'use client';

import { useState } from 'react';
import { Controller, useForm } from 'react-hook-form';
import { z } from 'zod';

import {
  Alert,
  Button,
  Dialog,
  DialogTrigger,
  Form,
  NumberField,
  showToast
} from '@/components/ui';
import { api, errorMessage } from '@/lib/api/client';
import type { components } from '@/lib/api/schema';

import { useSession } from '../../../session-context';

type ReplicaStatus = components['schemas']['SharedReplicaStatus'];
type ReplicaForm = components['schemas']['SetSharedReplicasRequest'];

export function SharedReplicas({
  status,
  releaseId,
  target,
  stale,
  onSaved
}: {
  status: ReplicaStatus;
  releaseId?: string | null;
  target: { event_id: string; challenge_id: string };
  stale: boolean;
  onSaved: (status: ReplicaStatus) => void;
}) {
  const { session } = useSession();
  const [open, setOpen] = useState(false);
  const {
    control,
    handleSubmit,
    reset,
    setError,
    formState: { errors, isDirty, isSubmitting }
  } = useForm<ReplicaForm>({
    defaultValues: { replicas: Math.min(status.desired, status.maximum) }
  });

  const submit = handleSubmit(async (values) => {
    const parsed = z
      .object({ replicas: z.number().int().min(1).max(status.maximum) })
      .safeParse(values);
    if (!parsed.success) {
      setError('replicas', { message: `Enter a whole number from 1 to ${status.maximum}.` });
      return;
    }
    if (!session?.csrf_token) {
      setError('root', { message: 'Your session has expired. Sign in again to set replicas.' });
      return;
    }
    try {
      const { data, error } = await api.PUT(
        '/api/v1/events/{event_id}/challenges/{challenge_id}/shared-replicas',
        {
          body: parsed.data,
          headers: { 'x-csrf-token': session.csrf_token },
          params: { path: target },
          signal: AbortSignal.timeout(10000)
        }
      );
      if (!data) {
        setError('root', { message: errorMessage(error, 'Could not set replicas. Try again.') });
        return;
      }
      setOpen(false);
      onSaved(data);
      showToast({ title: 'Replica target saved', tone: 'success' });
    } catch {
      setError('root', {
        message: 'Could not confirm the replica target. Check your connection and try again.'
      });
    }
  });

  return (
    <div className="flex flex-wrap items-center justify-between gap-3">
      <dl aria-label="Shared replicas" className="m-0 flex flex-wrap gap-x-4 gap-y-2 text-sm">
        <div className="flex items-baseline gap-2">
          <dt className="text-text-muted">Serving</dt>
          <dd className="m-0 font-medium tabular-nums">{status.serving}</dd>
        </div>
        <div className="flex items-baseline gap-2">
          <dt className="text-text-muted">Target</dt>
          <dd className="m-0 font-medium tabular-nums">{status.desired}</dd>
        </div>
        {status.ready > 0 && status.serving_release_id !== releaseId ? (
          <div className="flex items-baseline gap-2">
            <dt className="text-text-muted">Staged</dt>
            <dd className="m-0 font-medium tabular-nums">{status.ready}</dd>
          </div>
        ) : null}
      </dl>
      <DialogTrigger
        isOpen={open}
        onOpenChange={(next) => {
          if (isSubmitting) return;
          if (next) reset({ replicas: Math.min(status.desired, status.maximum) });
          setOpen(next);
        }}
      >
        <Button isDisabled={stale} size="small" tone="secondary">
          Set replicas
        </Button>
        <Dialog title="Set replicas">
          <Form
            density="compact"
            onSubmit={(event) => void submit(event)}
            validationBehavior="aria"
          >
            <Controller
              control={control}
              name="replicas"
              render={({ field }) => (
                <NumberField
                  description={
                    field.value < status.desired
                      ? 'Removing replicas closes their connections and deletes their local data.'
                      : undefined
                  }
                  errorMessage={errors.replicas?.message}
                  isInvalid={Boolean(errors.replicas)}
                  isRequired
                  label="Replicas"
                  maxValue={status.maximum}
                  minValue={1}
                  name={field.name}
                  onBlur={field.onBlur}
                  onChange={field.onChange}
                  value={field.value}
                />
              )}
            />
            {errors.root?.message ? <Alert title={errors.root.message} tone="danger" /> : null}
            <div className="flex flex-wrap justify-end gap-2">
              <Button isDisabled={isSubmitting} slot="close" tone="quiet">
                Cancel
              </Button>
              <Button
                isDisabled={!isDirty && status.desired <= status.maximum}
                isLoading={isSubmitting}
                type="submit"
              >
                Set replicas
              </Button>
            </div>
          </Form>
        </Dialog>
      </DialogTrigger>
    </div>
  );
}
