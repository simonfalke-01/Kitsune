import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { ChallengeInstance } from './challenge-instance';
import type { InstanceResult, ManagedInstance } from './challenge-types';

const target = {
  active: true,
  challengeId: 'challenge-a',
  delivery: 'on_demand',
  eventId: 'event-a'
} as const;

function observed(instance: Partial<ManagedInstance> = {}): InstanceResult {
  return {
    ok: true,
    instance: {
      id: 'instance-a',
      challenge_id: target.challengeId,
      release_id: 'release-a',
      state: 'ready',
      failure: null,
      connection: { protocol: 'tcp', transport: 'websocket' },
      expires_at: '2099-07-23T18:00:00Z',
      shared: false,
      ...instance
    }
  };
}

describe('ChallengeInstance', () => {
  it('offers no actions for an unpublished release', () => {
    const read = vi.fn();
    render(<ChallengeInstance {...target} actions={{ read }} delivery={undefined} />);
    expect(screen.getByText('No instance release is available')).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Start instance' })).not.toBeInTheDocument();
    expect(read).not.toHaveBeenCalled();
  });

  it('submits one start request and shows the queued observation', async () => {
    const read = vi
      .fn()
      .mockResolvedValueOnce({ ok: true, instance: null })
      .mockResolvedValue(observed({ connection: null, state: 'requested' }));
    const start = vi.fn().mockResolvedValue(observed({ connection: null, state: 'requested' }));
    render(<ChallengeInstance {...target} actions={{ read, start }} />);
    const startButton = await screen.findByRole('button', { name: 'Start instance' });
    fireEvent.click(startButton);
    expect(await screen.findByText('Waiting for capacity')).toBeVisible();
    expect(start).toHaveBeenCalledExactlyOnceWith(target.challengeId, expect.any(AbortSignal));
    expect(screen.queryByRole('button', { name: 'Start instance' })).not.toBeInTheDocument();
  });

  it('leaves retry available after an admission failure', async () => {
    const read = vi.fn().mockResolvedValue({ ok: true, instance: null });
    const start = vi.fn().mockResolvedValue({ ok: false, status: 429 });
    render(<ChallengeInstance {...target} actions={{ read, start }} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Start instance' }));
    expect(
      await screen.findByText('All instance slots are in use. Try starting again shortly.')
    ).toBeVisible();
    expect(screen.getByRole('button', { name: 'Start instance' })).toBeEnabled();
  });

  it('connects to the shared gateway without exposing a stop action', async () => {
    const read = vi.fn().mockResolvedValue(observed({ shared: true, expires_at: null }));
    const stop = vi.fn();
    render(<ChallengeInstance {...target} actions={{ read, stop }} delivery="shared" />);
    expect(await screen.findByText('Ready')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Connect with kit' }));
    expect(screen.getByLabelText('Connection commands code')).toHaveTextContent(
      'kit orchestrate instance connect'
    );
    expect(screen.queryByRole('button', { name: 'Stop instance' })).not.toBeInTheDocument();
  });

  it('offers an isolated browser tab only when the instance advertises browser access', async () => {
    const read = vi
      .fn()
      .mockResolvedValue(observed({ connection: { browser_base: 'https://play.example.net' } }));
    render(<ChallengeInstance {...target} actions={{ read }} />);
    const open = await screen.findByRole('link', { name: 'Open challenge' });
    expect(open).toHaveAttribute('href', '/challenges/open?event=event-a&challenge=challenge-a');
    expect(open).toHaveAttribute('target', '_blank');
    expect(open).toHaveAttribute('rel', 'noopener');
    expect(screen.getByRole('button', { name: 'Connect with kit' })).toBeVisible();
  });

  it('pins stop to the instance named when the confirmation opened', async () => {
    const read = vi.fn().mockResolvedValue(observed());
    const stop = vi.fn().mockResolvedValue({ ok: false, status: 409 });
    render(<ChallengeInstance {...target} actions={{ read, stop }} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Stop instance' }));
    const dialog = await screen.findByRole('alertdialog', { name: 'Stop instance?' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Stop instance' }));
    expect(stop).toHaveBeenCalledExactlyOnceWith(
      target.challengeId,
      'instance-a',
      expect.any(AbortSignal)
    );
    expect(await within(dialog).findByText(/close the dialog/i)).toBeVisible();
  });

  it('rechecks on visibility and suspends connection instructions when status is stale', async () => {
    const read = vi
      .fn()
      .mockResolvedValueOnce(observed())
      .mockResolvedValue({ ok: false, status: 503 });
    render(<ChallengeInstance {...target} actions={{ read }} />);
    expect(await screen.findByRole('button', { name: 'Connect with kit' })).toBeVisible();
    fireEvent(document, new Event('visibilitychange'));
    expect(await screen.findByText('Status unconfirmed')).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Connect with kit' })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Retry' })).toBeEnabled();
    read.mockResolvedValue(observed());
    fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
    await waitFor(() =>
      expect(screen.getByRole('button', { name: 'Connect with kit' })).toBeVisible()
    );
  });
});
