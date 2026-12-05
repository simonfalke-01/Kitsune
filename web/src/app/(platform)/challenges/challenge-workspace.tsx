'use client';

import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';

import { ChallengeCollapsedRail } from './challenge-collapsed-rail';
import { ChallengeCollection, type ChallengeCollectionHandle } from './challenge-collection';
import { ChallengeDetail } from './challenge-detail';
import { ChallengeEventTrail } from './challenge-event-trail';
import {
  challengePresentationSettingsStub,
  type FirstBloodEdgeColor,
  type FirstBloodHighlightColor,
  type FlagSubmitSuccessEffect
} from './challenge-presentation';
import {
  challengeWorkspaceMemorySnapshot,
  getServerChallengeWorkspaceMemorySnapshot,
  parseChallengeWorkspaceMemory,
  rememberChallengeListScroll,
  subscribeToChallengeWorkspaceMemory,
  type ChallengeDetailTab
} from './challenge-workspace-memory';
import {
  appendCurrentCompetitorSolve,
  createChallengeEventStandingStub,
  createChallengeSolveContextMap,
  type ChallengeCompetitorStub,
  type ChallengeSolveContext,
  type ChallengeSolveEntry
} from './challenge-solve-stub';
import type { ChallengeStandings, ChallengeWorkspaceActions } from './challenge-types';
import { useChallengeStandings } from './use-challenge-standings';
import type { ChallengePresenceStatus } from './use-challenge-presence';
import type { RealtimeStatus } from '@/app/realtime-context';
import {
  Sheet,
  SplitWorkspace,
  type SplitWorkspaceHandle,
  WorkspacePlaceholder
} from '@/components/ui';
import type { ChallengePresenceMember } from '@/lib/api/client';
import type { ChallengeExperience } from '@/lib/challenges';

export type { ChallengeWorkspaceActions } from './challenge-types';

const desktopMediaQuery = '(min-width: 48rem)';

function subscribeToDesktop(change: () => void): () => void {
  const query = window.matchMedia(desktopMediaQuery);
  query.addEventListener('change', change);

  return () => {
    query.removeEventListener('change', change);
  };
}

function getIsDesktop(): boolean {
  return window.matchMedia(desktopMediaQuery).matches;
}

export interface ChallengeWorkspaceProps {
  actions: ChallengeWorkspaceActions;
  challenges: ChallengeExperience[];
  currentCompetitor: ChallengeCompetitorStub;
  eventId: string;
  eventName: string;
  isDemo?: boolean;
  eventStartedAt?: string | null;
  firstBloodEdgeColor?: FirstBloodEdgeColor;
  firstBloodHighlightColor?: FirstBloodHighlightColor;
  flagSubmitSuccessEffect?: FlagSubmitSuccessEffect;
  getChallengeHref?: (challengeId: string, tab: ChallengeDetailTab) => string;
  onChallengeChanged?: () => Promise<void>;
  onClearSelection: () => void;
  onSelectChallenge?: (challengeId: string, tab: ChallengeDetailTab) => void;
  onSelectTab?: (challengeId: string, tab: ChallengeDetailTab) => void;
  presenceMembers?: ChallengePresenceMember[];
  presenceStatus?: ChallengePresenceStatus;
  realtimeStatus?: RealtimeStatus;
  selectedChallengeId: string | null;
  selectedChallengeTab?: ChallengeDetailTab;
}

interface ImmediateSelection {
  current: string | null;
  sourceTab: ChallengeDetailTab;
  source: string | null;
  tab: ChallengeDetailTab;
}

const scrollMemoryDelay = 120;
const splitShortcutStep = 4;

function isTextEntryTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) {
    return false;
  }

  return (
    target.isContentEditable ||
    Boolean(target.closest('input, textarea, select, [contenteditable="true"]'))
  );
}

function availableTab(
  challenge: ChallengeExperience | null | undefined,
  requestedTab: ChallengeDetailTab,
  actions: ChallengeWorkspaceActions
): ChallengeDetailTab {
  if (
    requestedTab === 'writeup' &&
    (!challenge?.solved ||
      !challenge.writeups_enabled ||
      !actions.loadWriteup ||
      !actions.saveWriteup)
  ) {
    return 'details';
  }

  return requestedTab;
}

export function ChallengeWorkspace({
  actions,
  challenges,
  currentCompetitor,
  eventId,
  eventName,
  isDemo = false,
  eventStartedAt,
  firstBloodEdgeColor = challengePresentationSettingsStub.firstBloodEdgeColor,
  firstBloodHighlightColor = challengePresentationSettingsStub.firstBloodHighlightColor,
  flagSubmitSuccessEffect = challengePresentationSettingsStub.flagSubmitSuccessEffect,
  getChallengeHref,
  onChallengeChanged,
  onClearSelection,
  onSelectChallenge,
  onSelectTab,
  presenceMembers = [],
  presenceStatus = 'idle',
  realtimeStatus = 'disabled',
  selectedChallengeId,
  selectedChallengeTab = 'details'
}: ChallengeWorkspaceProps) {
  const isDesktop = useSyncExternalStore(subscribeToDesktop, getIsDesktop, () => true);
  const getMemorySnapshot = useCallback(() => challengeWorkspaceMemorySnapshot(eventId), [eventId]);
  const memorySnapshot = useSyncExternalStore(
    subscribeToChallengeWorkspaceMemory,
    getMemorySnapshot,
    getServerChallengeWorkspaceMemorySnapshot
  );
  const workspaceMemory = useMemo(
    () => parseChallengeWorkspaceMemory(memorySnapshot),
    [memorySnapshot]
  );
  const requestedChallenge = challenges.find((challenge) => challenge.id === selectedChallengeId);
  const requestedTab = availableTab(requestedChallenge, selectedChallengeTab, actions);
  const [immediateSelection, setImmediateSelection] = useState<ImmediateSelection>({
    current: selectedChallengeId,
    source: selectedChallengeId,
    sourceTab: requestedTab,
    tab: requestedTab
  });
  const [optimisticSolveTimes, setOptimisticSolveTimes] = useState<ReadonlyMap<string, string>>(
    new Map()
  );
  const [isShortcutHelpOpen, setIsShortcutHelpOpen] = useState(false);
  const [focusedChallengeId, setFocusedChallengeId] = useState<string | null>(null);
  let immediateSelectedChallengeId = immediateSelection.current;
  let immediateSelectedTab = immediateSelection.tab;

  if (
    immediateSelection.source !== selectedChallengeId ||
    immediateSelection.sourceTab !== requestedTab
  ) {
    immediateSelectedChallengeId = selectedChallengeId;
    immediateSelectedTab = requestedTab;
    setImmediateSelection({
      current: selectedChallengeId,
      source: selectedChallengeId,
      sourceTab: requestedTab,
      tab: requestedTab
    });
  }
  const collectionScrollRef = useRef<HTMLDivElement>(null);
  const challengeCollectionRef = useRef<ChallengeCollectionHandle>(null);
  const collectionScrollTimerRef = useRef<number | null>(null);
  const collapsedRailRef = useRef<HTMLElement>(null);
  const answerInputRef = useRef<HTMLInputElement>(null);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const splitWorkspaceRef = useRef<SplitWorkspaceHandle>(null);
  const restoreSelectionFocusRef = useRef(false);
  const selectionTriggerRef = useRef<HTMLElement | null>(null);
  const displayedChallenges = useMemo(() => {
    return challenges.map((challenge) => {
      return optimisticSolveTimes.has(challenge.id) ? { ...challenge, solved: true } : challenge;
    });
  }, [challenges, optimisticSolveTimes]);
  const selectedChallenge =
    displayedChallenges.find((challenge) => challenge.id === immediateSelectedChallengeId) ?? null;
  const standings = useChallengeStandings(
    isDemo || selectedChallenge?.solveCount == null ? undefined : actions.loadSolves,
    selectedChallenge?.id ?? null,
    challenges
  );
  const baseSolveContexts = useMemo(() => {
    if (!isDemo) return new Map<string, ChallengeSolveContext>();
    return createChallengeSolveContextMap({
      challenges,
      currentCompetitor,
      eventStartedAt
    });
  }, [challenges, currentCompetitor, eventStartedAt, isDemo]);
  const solveContexts = useMemo(() => {
    const next = new Map(baseSolveContexts);
    if (!isDemo && selectedChallenge) {
      const published = standings.data;
      next.set(selectedChallenge.id, {
        currentCompetitor,
        entries: published?.entries.map(solveEntry) ?? [],
        selfEntry: published?.self_entry ? solveEntry(published.self_entry) : null,
        eventStartedAt: eventStartedAt ?? null,
        totalSolves: published ? (published.total_solves ?? null) : selectedChallenge.solveCount
      });
      return next;
    }

    for (const [challengeId, solvedAt] of optimisticSolveTimes) {
      const context = next.get(challengeId);

      if (context) {
        next.set(challengeId, appendCurrentCompetitorSolve(context, currentCompetitor, solvedAt));
      }
    }

    return next;
  }, [
    baseSolveContexts,
    currentCompetitor,
    eventStartedAt,
    isDemo,
    optimisticSolveTimes,
    selectedChallenge,
    standings.data
  ]);
  const demoStanding = useMemo(() => {
    if (!isDemo) return null;
    const stub = createChallengeEventStandingStub({
      challenges: displayedChallenges,
      currentCompetitor,
      eventId,
      eventStartedAt
    });

    return {
      rank: stub.rank,
      score: stub.nearbyStandings.find((entry) => entry.isSelf)?.points ?? 0,
      scoreSeries: stub.scoreSeries,
      solves: displayedChallenges.filter((challenge) => challenge.solved).length,
      totalCompetitors: stub.totalCompetitors
    };
  }, [currentCompetitor, displayedChallenges, eventId, eventStartedAt, isDemo]);
  const isFocusModeActive = focusedChallengeId === selectedChallenge?.id;
  const presenceByChallenge = useMemo(() => {
    const grouped = new Map<string, ChallengePresenceMember[]>();

    for (const member of presenceMembers) {
      const current = grouped.get(member.challenge_id) ?? [];
      current.push(member);
      grouped.set(member.challenge_id, current);
    }

    return grouped;
  }, [presenceMembers]);
  immediateSelectedTab = availableTab(selectedChallenge, immediateSelectedTab, actions);
  const exitChallengeSearch = useCallback(() => {
    if (!challengeCollectionRef.current?.focusSelected()) {
      searchInputRef.current?.blur();
    }
  }, []);
  const restoreChallengeList = useCallback(() => {
    setFocusedChallengeId(null);
    window.requestAnimationFrame(() => {
      challengeCollectionRef.current?.focusSelected();
    });
  }, []);
  const collapseChallengeList = useCallback(() => {
    if (!selectedChallenge) {
      return;
    }

    setFocusedChallengeId(selectedChallenge.id);
    window.requestAnimationFrame(() => {
      collapsedRailRef.current?.querySelector<HTMLElement>('button')?.focus();
    });
  }, [selectedChallenge]);

  useEffect(() => {
    const scrollOwner = collectionScrollRef.current;

    if (scrollOwner) {
      scrollOwner.scrollTop = workspaceMemory.listScrollTop;
    }
  }, [eventId, isDesktop, workspaceMemory.listScrollTop]);

  useEffect(() => {
    const scrollOwner = collectionScrollRef.current;

    return () => {
      if (collectionScrollTimerRef.current) {
        window.clearTimeout(collectionScrollTimerRef.current);
      }

      if (scrollOwner) {
        rememberChallengeListScroll(eventId, scrollOwner.scrollTop);
      }
    };
  }, [eventId, isDesktop]);

  useEffect(() => {
    if (selectedChallengeId || !restoreSelectionFocusRef.current) {
      return;
    }

    restoreSelectionFocusRef.current = false;
    window.requestAnimationFrame(() => {
      selectionTriggerRef.current?.focus();
    });
  }, [selectedChallengeId]);

  function clearSelection(restoreFocus: boolean) {
    restoreSelectionFocusRef.current = restoreFocus;
    setFocusedChallengeId(null);
    setImmediateSelection({
      current: null,
      source: selectedChallengeId,
      sourceTab: selectedChallengeTab,
      tab: 'details'
    });
    onClearSelection();
  }

  function closeDetail() {
    clearSelection(true);
  }

  const selectChallenge = useCallback(
    (challengeId: string, trigger: HTMLElement) => {
      selectionTriggerRef.current = trigger;
      setImmediateSelection({
        current: challengeId,
        source: selectedChallengeId,
        sourceTab: selectedChallengeTab,
        tab: 'details'
      });
      onSelectChallenge?.(challengeId, 'details');
    },
    [onSelectChallenge, selectedChallengeId, selectedChallengeTab]
  );

  const selectTab = useCallback(
    (tab: ChallengeDetailTab) => {
      if (!selectedChallenge) {
        return;
      }

      const resolvedTab = availableTab(selectedChallenge, tab, actions);
      setImmediateSelection((current) => ({
        ...current,
        tab: resolvedTab
      }));
      onSelectTab?.(selectedChallenge.id, resolvedTab);
    },
    [actions, onSelectTab, selectedChallenge]
  );

  function rememberCollectionScroll(scrollTop: number) {
    if (collectionScrollTimerRef.current) {
      window.clearTimeout(collectionScrollTimerRef.current);
    }

    collectionScrollTimerRef.current = window.setTimeout(() => {
      rememberChallengeListScroll(eventId, scrollTop);
      collectionScrollTimerRef.current = null;
    }, scrollMemoryDelay);
  }

  useEffect(() => {
    function handleChallengeMovement(event: globalThis.KeyboardEvent) {
      const key = event.key.toLocaleLowerCase();
      const hasOpenOverlay = Boolean(
        document.querySelector('[role="dialog"], [role="alertdialog"]')
      );

      if (
        event.defaultPrevented ||
        event.isComposing ||
        event.metaKey ||
        event.ctrlKey ||
        event.altKey ||
        hasOpenOverlay ||
        isFocusModeActive ||
        isTextEntryTarget(event.target) ||
        (key !== 'j' && key !== 'k')
      ) {
        return;
      }

      event.preventDefault();
      challengeCollectionRef.current?.moveSelection(key === 'j' ? 1 : -1);
    }

    function handleWorkspaceShortcut(event: globalThis.KeyboardEvent) {
      const hasOpenOverlay = Boolean(
        document.querySelector('[role="dialog"], [role="alertdialog"]')
      );

      if (event.key === 'Escape' && event.target === searchInputRef.current) {
        event.preventDefault();
        exitChallengeSearch();
        return;
      }

      if (event.key === 'Escape' && isFocusModeActive && !hasOpenOverlay) {
        event.preventDefault();
        restoreChallengeList();
        return;
      }

      if (
        event.defaultPrevented ||
        event.isComposing ||
        event.metaKey ||
        event.ctrlKey ||
        event.altKey ||
        isTextEntryTarget(event.target)
      ) {
        return;
      }

      const key = event.key.toLocaleLowerCase();

      if (event.key === '?' && (!hasOpenOverlay || isShortcutHelpOpen)) {
        event.preventDefault();
        setIsShortcutHelpOpen((current) => !current);
        return;
      }

      if (hasOpenOverlay) {
        return;
      }

      if (event.key === '/') {
        event.preventDefault();
        searchInputRef.current?.focus();
        searchInputRef.current?.select();
        return;
      }

      if (!isFocusModeActive && key === 'x') {
        event.preventDefault();
        challengeCollectionRef.current?.toggleSolvedVisibility();
        return;
      }

      if (!isFocusModeActive && key === 'e') {
        event.preventDefault();
        challengeCollectionRef.current?.toggleCategories();
        return;
      }

      if (selectedChallenge && (key === 'd' || key === 's' || key === 'h')) {
        event.preventDefault();
        selectTab(key === 'd' ? 'details' : key === 's' ? 'solves' : 'hints');
        return;
      }

      if (selectedChallenge && key === 'a') {
        event.preventDefault();
        answerInputRef.current?.focus();
        return;
      }

      if (isDesktop && selectedChallenge && key === 'f') {
        event.preventDefault();
        if (isFocusModeActive) {
          restoreChallengeList();
        } else {
          collapseChallengeList();
        }
        return;
      }

      if (!isFocusModeActive && isDesktop && (event.key === '[' || event.key === ']')) {
        event.preventDefault();
        splitWorkspaceRef.current?.adjustBy(
          event.key === '[' ? -splitShortcutStep : splitShortcutStep
        );
        return;
      }
    }

    window.addEventListener('keydown', handleChallengeMovement, { capture: true });
    window.addEventListener('keydown', handleWorkspaceShortcut);
    return () => {
      window.removeEventListener('keydown', handleChallengeMovement, { capture: true });
      window.removeEventListener('keydown', handleWorkspaceShortcut);
    };
  }, [
    exitChallengeSearch,
    collapseChallengeList,
    isDesktop,
    isFocusModeActive,
    isShortcutHelpOpen,
    restoreChallengeList,
    selectChallenge,
    selectTab,
    selectedChallenge
  ]);

  function handleSolved(challengeId: string, solvedAt: string) {
    setOptimisticSolveTimes((current) => {
      const next = new Map(current);
      next.set(challengeId, solvedAt);
      return next;
    });
  }

  const collection = (
    <ChallengeCollection
      challenges={displayedChallenges}
      eventId={eventId}
      firstBloodHighlightColor={firstBloodHighlightColor}
      onCollapseChallengeList={isDesktop && selectedChallenge ? collapseChallengeList : undefined}
      onClearSelectedChallenge={() => {
        clearSelection(false);
      }}
      onSelectChallenge={(challengeId, trigger) => {
        selectChallenge(challengeId, trigger);
      }}
      ref={challengeCollectionRef}
      selectedChallengeId={immediateSelectedChallengeId}
      searchInputRef={searchInputRef}
      solveContexts={solveContexts}
      presenceByChallenge={presenceByChallenge}
    />
  );
  const detail = selectedChallenge ? (
    <ChallengeDetail
      actions={actions}
      answerInputRef={answerInputRef}
      challenge={selectedChallenge}
      eventId={eventId}
      firstBloodEdgeColor={firstBloodEdgeColor}
      firstBloodHighlightColor={firstBloodHighlightColor}
      flagSubmitSuccessEffect={flagSubmitSuccessEffect}
      key={selectedChallenge.id}
      onChallengeChanged={onChallengeChanged}
      onSolved={handleSolved}
      onTabChange={selectTab}
      selectedTab={immediateSelectedTab}
      shareHref={getChallengeHref?.(selectedChallenge.id, 'details')}
      showListFocusLink
      solveContext={solveContexts.get(selectedChallenge.id)!}
      standings={isDemo ? undefined : standings}
    />
  ) : (
    <WorkspacePlaceholder className="h-full" title="No challenge selected" />
  );

  return (
    <div className="flex h-full min-h-0 flex-col gap-3" data-event-id={eventId}>
      <ChallengeEventTrail
        challenges={displayedChallenges}
        eventName={eventName}
        isShortcutHelpOpen={isShortcutHelpOpen}
        onShortcutHelpOpenChange={setIsShortcutHelpOpen}
        demoStanding={demoStanding}
        presenceStatus={presenceStatus}
        realtimeStatus={realtimeStatus}
      />
      {isDesktop ? (
        <div className="min-h-0 flex-1">
          <SplitWorkspace
            appearance="workspace"
            ariaLabel="Challenge list width"
            collapsedLeft={
              <ChallengeCollapsedRail
                onShowChallengeList={() => {
                  restoreChallengeList();
                }}
                railRef={collapsedRailRef}
              />
            }
            defaultValue={34}
            excludeLeftFromTabOrder
            left={collection}
            isLeftCollapsed={isFocusModeActive}
            maximum={48}
            minimum={20}
            leftScrollRef={collectionScrollRef}
            onLeftScroll={(event) => {
              rememberCollectionScroll(event.currentTarget.scrollTop);
            }}
            persistenceKey="challenge-list"
            right={detail}
            workspaceHandleRef={splitWorkspaceRef}
          />
        </div>
      ) : (
        <div
          className="min-h-0 flex-1 overflow-y-auto rounded-md bg-surface-raised"
          onScroll={(event) => {
            rememberCollectionScroll(event.currentTarget.scrollTop);
          }}
          ref={collectionScrollRef}
          tabIndex={-1}
        >
          {collection}
        </div>
      )}
      {!isDesktop && selectedChallenge ? (
        <Sheet
          contentClassName="p-0"
          isOpen
          onOpenChange={(open) => {
            if (!open) {
              closeDetail();
            }
          }}
          title={selectedChallenge.name}
        >
          <ChallengeDetail
            actions={actions}
            answerInputRef={answerInputRef}
            challenge={selectedChallenge}
            eventId={eventId}
            firstBloodEdgeColor={firstBloodEdgeColor}
            firstBloodHighlightColor={firstBloodHighlightColor}
            flagSubmitSuccessEffect={flagSubmitSuccessEffect}
            key={selectedChallenge.id}
            onChallengeChanged={onChallengeChanged}
            onSolved={handleSolved}
            onTabChange={selectTab}
            selectedTab={immediateSelectedTab}
            shareHref={getChallengeHref?.(selectedChallenge.id, 'details')}
            showTitle={false}
            solveContext={solveContexts.get(selectedChallenge.id)!}
            standings={isDemo ? undefined : standings}
          />
        </Sheet>
      ) : null}
    </div>
  );
}

function solveEntry(entry: ChallengeStandings['entries'][number]): ChallengeSolveEntry {
  return {
    id: entry.competitor_id,
    competitorId: entry.competitor_id,
    competitorName: entry.competitor_name,
    deltaMs: Date.parse(entry.solved_at) - Date.parse(entry.first_solved_at),
    rank: entry.rank,
    solvedAt: entry.solved_at,
    isSelf: entry.is_self
  };
}
