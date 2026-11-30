import { Keyboard } from 'lucide-react';
import { useEffect, useState } from 'react';

import type { ChallengePresenceStatus } from './use-challenge-presence';
import type { EventStandingSummary } from '@/app/event-standing-context';
import type { RealtimeStatus } from '@/app/realtime-context';
import { AppHeader } from '@/components/layout/app-shell';
import {
  Dialog,
  DialogTrigger,
  IconButton,
  KeyboardKey,
  StatusIndicator,
  Tooltip,
  TooltipTrigger
} from '@/components/ui';
import { challengeProgress, type ChallengeExperience } from '@/lib/challenges';

interface ChallengeEventTrailProps {
  challenges: ChallengeExperience[];
  eventName: string;
  isShortcutHelpOpen: boolean;
  onShortcutHelpOpenChange: (open: boolean) => void;
  presenceStatus: ChallengePresenceStatus;
  realtimeStatus: RealtimeStatus;
  /** Frontend demo standing, used only when no live standing exists. */
  demoStanding: EventStandingSummary | null;
}

const challengeShortcuts = [
  { keys: ['/'], label: 'Search challenges' },
  { keys: ['J', 'K'], label: 'Move challenge selection' },
  { keys: ['Enter'], label: 'Open focused challenge' },
  { keys: ['X'], label: 'Toggle solved challenges' },
  { keys: ['E'], label: 'Toggle challenge categories' },
  { keys: ['D'], label: 'Open details' },
  { keys: ['S'], label: 'Open solves' },
  { keys: ['H'], label: 'Open hints' },
  { keys: ['A'], label: 'Focus answer field' },
  { keys: ['F'], label: 'Toggle challenge list' },
  { keys: ['[', ']'], label: 'Resize challenge list' },
  { keys: ['?'], label: 'Show shortcuts' }
] as const;

export function ChallengeEventTrail({
  challenges,
  demoStanding,
  eventName,
  isShortcutHelpOpen,
  onShortcutHelpOpenChange,
  presenceStatus,
  realtimeStatus
}: ChallengeEventTrailProps) {
  const progress = challengeProgress(challenges);
  const [showInitialConnection, setShowInitialConnection] = useState(false);

  useEffect(() => {
    if (realtimeStatus !== 'connecting') {
      return;
    }

    const timer = window.setTimeout(() => {
      setShowInitialConnection(true);
    }, 1_500);

    return () => window.clearTimeout(timer);
  }, [realtimeStatus]);

  const connectionLabel =
    realtimeStatus === 'offline'
      ? 'Offline'
      : realtimeStatus === 'reconnecting'
        ? 'Reconnecting'
        : realtimeStatus === 'connecting' && showInitialConnection
          ? 'Connecting'
          : realtimeStatus === 'connected' && presenceStatus === 'error'
            ? 'Team presence unavailable'
            : null;

  return (
    <AppHeader
      actions={
        <TooltipTrigger>
          <DialogTrigger isOpen={isShortcutHelpOpen} onOpenChange={onShortcutHelpOpenChange}>
            <IconButton label="Keyboard shortcuts">
              <Keyboard aria-hidden className="size-4" />
            </IconButton>
            <Dialog title="Keyboard shortcuts">
              <dl className="m-0 grid gap-3">
                {challengeShortcuts.map((shortcut) => (
                  <div className="flex items-center justify-between gap-6" key={shortcut.label}>
                    <dt className="text-sm text-text-muted">{shortcut.label}</dt>
                    <dd className="m-0 flex shrink-0 items-center gap-1">
                      {shortcut.keys.map((key) => (
                        <KeyboardKey key={key}>{key}</KeyboardKey>
                      ))}
                    </dd>
                  </div>
                ))}
              </dl>
            </Dialog>
          </DialogTrigger>
          <Tooltip>Keyboard shortcuts</Tooltip>
        </TooltipTrigger>
      }
      appearance="workspace"
      brandLabel={eventName}
      fallbackStanding={demoStanding}
      progress={progress}
      status={
        connectionLabel ? (
          <StatusIndicator aria-live="polite" label={connectionLabel} tone="warning" />
        ) : null
      }
    />
  );
}
