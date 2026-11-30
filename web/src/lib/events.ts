import type { ChallengeSummary, EventSummary } from './api/client';

export const publicDemoEventName = 'SML';

type WireChallenge = Omit<ChallengeSummary, 'survey'> & {
  survey: Array<
    Omit<ChallengeSummary['survey'][number], 'range'> & {
      range?: number[] | null;
    }
  >;
};

const eventStatePriority: Readonly<Record<string, number>> = {
  live: 0,
  scheduled: 1,
  paused: 2,
  draft: 3,
  ended: 4,
  archived: 5
};

export function chooseDefaultEvent(events: readonly EventSummary[]): EventSummary | null {
  const sorted = [...events].sort((left, right) => {
    const leftPriority = eventStatePriority[left.state] ?? Number.MAX_SAFE_INTEGER;
    const rightPriority = eventStatePriority[right.state] ?? Number.MAX_SAFE_INTEGER;
    const stateDifference = leftPriority - rightPriority;

    if (stateDifference !== 0) {
      return stateDifference;
    }

    return left.name.localeCompare(right.name);
  });

  return sorted[0] ?? null;
}

export function normalizeChallenge(challenge: WireChallenge): ChallengeSummary {
  return {
    ...challenge,
    survey: challenge.survey.map((question) => {
      const range = question.range;
      const start = range?.[0];
      const end = range?.[1];
      const normalizedRange: [number, number] | null =
        typeof start === 'number' && typeof end === 'number' ? [start, end] : null;

      return {
        ...question,
        range: normalizedRange
      };
    })
  };
}

function compactDuration(milliseconds: number): string {
  const totalMinutes = Math.max(1, Math.ceil(milliseconds / 60_000));
  const days = Math.floor(totalMinutes / 1_440);
  const hours = Math.floor((totalMinutes % 1_440) / 60);
  const minutes = totalMinutes % 60;

  if (days > 0) {
    return hours > 0 ? `${days}d ${hours}h` : `${days}d`;
  }

  if (hours > 0) {
    return minutes > 0 ? `${hours}h ${minutes}m` : `${hours}h`;
  }

  return `${minutes}m`;
}

/** The one phase fact a competitor acts on: time until start or end, or the terminal state. */
export function eventPhaseLabel(
  event: Pick<EventSummary, 'ends_at' | 'starts_at' | 'state'>,
  now: number
): string | null {
  const startsAt = event.starts_at ? Date.parse(event.starts_at) : Number.NaN;
  const endsAt = event.ends_at ? Date.parse(event.ends_at) : Number.NaN;

  if (event.state === 'paused') {
    return 'Paused';
  }

  if (event.state === 'ended' || event.state === 'archived') {
    return 'Ended';
  }

  if (Number.isFinite(startsAt) && now < startsAt) {
    return `Starts in ${compactDuration(startsAt - now)}`;
  }

  if (Number.isFinite(endsAt)) {
    return now < endsAt ? `Ends in ${compactDuration(endsAt - now)}` : 'Ended';
  }

  return event.state === 'scheduled' ? 'Scheduled' : null;
}

export function formatEventDate(value: string | null | undefined): string | null {
  if (!value) {
    return null;
  }

  const date = new Date(value);

  if (Number.isNaN(date.getTime())) {
    return null;
  }

  return `${new Intl.DateTimeFormat('en', {
    day: 'numeric',
    hour: '2-digit',
    hourCycle: 'h23',
    minute: '2-digit',
    month: 'short',
    timeZone: 'UTC'
  }).format(date)} UTC`;
}
