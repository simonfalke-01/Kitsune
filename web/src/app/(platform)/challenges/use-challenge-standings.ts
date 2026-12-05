import { useEffect, useMemo, useRef, useState } from 'react';

import type { ChallengeStandings, ChallengeWorkspaceActions } from './challenge-types';

type Loader = NonNullable<ChallengeWorkspaceActions['loadSolves']>;

export function useChallengeStandings(
  load: Loader | undefined,
  challengeId: string | null,
  catalogue: object
) {
  const [revision, setRevision] = useState(0);
  const request = useMemo(
    () => ({ load, challengeId, catalogue, revision }),
    [load, challengeId, catalogue, revision]
  );
  const [snapshot, setSnapshot] = useState<{
    request: typeof request;
    data?: ChallengeStandings;
  }>();
  const [more, setMore] = useState<{ request: typeof request; failed: boolean }>();
  const controllerRef = useRef<AbortController | null>(null);
  const loadingMore = useRef(false);

  useEffect(() => {
    if (!request.load || !request.challengeId) return;
    const controller = new AbortController();
    controllerRef.current = controller;
    loadingMore.current = false;
    void request.load(request.challengeId, undefined, bounded(controller)).then(
      (data) => {
        if (!controller.signal.aborted) setSnapshot({ request, data });
      },
      () => {
        if (!controller.signal.aborted) setSnapshot({ request });
      }
    );
    return () => controller.abort();
  }, [request]);

  const current = snapshot?.request === request ? snapshot : undefined;
  const data = current?.data;
  const paging = more?.request === request ? more : undefined;

  async function loadMore() {
    const controller = controllerRef.current;
    if (!controller || !load || !challengeId || !data?.next_after || loadingMore.current) return;
    loadingMore.current = true;
    setMore({ request, failed: false });
    try {
      const page = await load(challengeId, data.next_after, bounded(controller));
      if (controller.signal.aborted) return;
      if (page.hidden) {
        setSnapshot({ request, data: page });
      } else if (page.frozen !== data.frozen || page.total_solves !== data.total_solves) {
        setRevision((value) => value + 1);
      } else {
        setSnapshot({ request, data: { ...page, entries: [...data.entries, ...page.entries] } });
      }
      setMore(undefined);
    } catch {
      if (!controller.signal.aborted) setMore({ request, failed: true });
    } finally {
      if (!controller.signal.aborted) loadingMore.current = false;
    }
  }

  return {
    data,
    failed: Boolean(current && !data),
    loading: Boolean(load && challengeId && !current),
    pageFailed: paging?.failed === true,
    paging: paging?.failed === false,
    loadMore,
    retry: () => setRevision((value) => value + 1)
  };
}

function bounded(controller: AbortController) {
  return AbortSignal.any([controller.signal, AbortSignal.timeout(10000)]);
}
