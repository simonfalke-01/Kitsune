import type { ChallengeWorkspaceActions, InstanceResult, ManagedInstance } from './challenge-types';
import { api } from '@/lib/api/client';

function requireData<T>(data: T | undefined): T {
  if (data === undefined) {
    throw new Error('Challenge request failed');
  }

  return data;
}

const instancePath = '/api/v1/events/{event_id}/challenges/{challenge_id}/instance';

function instanceResult(result: { response: Response; data?: ManagedInstance }): InstanceResult {
  if (result.response.status === 204) return { ok: true, instance: null };
  if (result.data) return { ok: true, instance: result.data };
  return { ok: false, status: result.response.status };
}

export function createChallengeApiActions(
  eventId: string,
  csrfToken: string,
  canManageInstance: boolean,
  canReadStandings: boolean
): ChallengeWorkspaceActions {
  const mutationHeaders = {
    'x-csrf-token': csrfToken
  };

  return {
    ...(canReadStandings
      ? {
          async loadSolves(challengeId, after, signal) {
            const result = await api.GET(
              '/api/v1/events/{event_id}/challenges/{challenge_id}/solves',
              {
                params: {
                  path: { event_id: eventId, challenge_id: challengeId },
                  query: { after }
                },
                signal
              }
            );
            return requireData(result.data);
          }
        }
      : {}),
    instances: {
      async read(challengeId, signal) {
        return instanceResult(
          await api.GET(instancePath, {
            params: { path: { event_id: eventId, challenge_id: challengeId } },
            signal
          })
        );
      },
      ...(canManageInstance
        ? {
            async start(challengeId, signal) {
              return instanceResult(
                await api.POST(instancePath, {
                  params: { path: { event_id: eventId, challenge_id: challengeId } },
                  headers: mutationHeaders,
                  signal
                })
              );
            },
            async stop(challengeId, instanceId, signal) {
              return instanceResult(
                await api.DELETE(instancePath, {
                  params: {
                    path: { event_id: eventId, challenge_id: challengeId },
                    query: { expected_instance: instanceId }
                  },
                  headers: mutationHeaders,
                  signal
                })
              );
            }
          }
        : {})
    },
    async loadHints(challengeId) {
      const result = await api.GET('/api/v1/events/{event_id}/challenges/{challenge_id}/hints', {
        params: {
          path: {
            challenge_id: challengeId,
            event_id: eventId
          }
        }
      });
      return requireData(result.data);
    },
    async loadWriteup(challengeId) {
      const result = await api.GET('/api/v1/events/{event_id}/challenges/{challenge_id}/writeup', {
        params: {
          path: {
            challenge_id: challengeId,
            event_id: eventId
          }
        }
      });

      if (result.response.status === 404) {
        return null;
      }

      return requireData(result.data);
    },
    async saveWriteup(challengeId, input) {
      const result = await api.PUT('/api/v1/events/{event_id}/challenges/{challenge_id}/writeup', {
        body: input,
        headers: mutationHeaders,
        params: {
          path: {
            challenge_id: challengeId,
            event_id: eventId
          }
        }
      });
      return requireData(result.data);
    },
    async submitAnswer(challengeId, answer) {
      const result = await api.POST(
        '/api/v1/events/{event_id}/challenges/{challenge_id}/submissions',
        {
          body: {
            answer,
            idempotency_key: crypto.randomUUID()
          },
          headers: mutationHeaders,
          params: {
            path: {
              challenge_id: challengeId,
              event_id: eventId
            }
          }
        }
      );
      return requireData(result.data);
    },
    async submitSurvey(challengeId, answers) {
      const result = await api.POST('/api/v1/events/{event_id}/challenges/{challenge_id}/survey', {
        body: {
          answers
        },
        headers: mutationHeaders,
        params: {
          path: {
            challenge_id: challengeId,
            event_id: eventId
          }
        }
      });
      return requireData(result.data);
    },
    async unlockHint(challengeId, hintId) {
      const result = await api.POST(
        '/api/v1/events/{event_id}/challenges/{challenge_id}/hints/{hint_id}/unlock',
        {
          headers: mutationHeaders,
          params: {
            path: {
              challenge_id: challengeId,
              event_id: eventId,
              hint_id: hintId
            }
          }
        }
      );
      return requireData(result.data);
    }
  };
}
