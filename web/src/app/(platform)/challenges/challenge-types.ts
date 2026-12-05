import type {
  ChallengeHint,
  HintUnlockReceipt,
  SaveWriteupInput,
  SubmissionReceipt,
  SurveyReceipt,
  Writeup
} from '@/lib/api/client';
import type { components } from '@/lib/api/schema';

export type ManagedInstance = components['schemas']['ManagedInstanceResponse'];
export type ChallengeStandings = components['schemas']['StandingsResponse'];
export type InstanceResult =
  { ok: true; instance: ManagedInstance | null } | { ok: false; status: number };

export interface ChallengeInstanceActions {
  read: (challengeId: string, signal: AbortSignal) => Promise<InstanceResult>;
  start?: (challengeId: string, signal: AbortSignal) => Promise<InstanceResult>;
  stop?: (challengeId: string, instanceId: string, signal: AbortSignal) => Promise<InstanceResult>;
}

export interface ChallengeWorkspaceActions {
  instances?: ChallengeInstanceActions;
  loadSolves?: (
    challengeId: string,
    after: number | undefined,
    signal: AbortSignal
  ) => Promise<ChallengeStandings>;
  loadHints: (challengeId: string) => Promise<ChallengeHint[]>;
  loadWriteup?: (challengeId: string) => Promise<Writeup | null>;
  saveWriteup?: (challengeId: string, input: SaveWriteupInput) => Promise<Writeup>;
  submitAnswer: (challengeId: string, answer: string) => Promise<SubmissionReceipt>;
  submitSurvey: (challengeId: string, answers: Record<string, number>) => Promise<SurveyReceipt>;
  unlockHint: (challengeId: string, hintId: number) => Promise<HintUnlockReceipt>;
}
