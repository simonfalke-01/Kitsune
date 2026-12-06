'use client';

import { LogOut, Menu as MenuIcon, Moon, Sun } from 'lucide-react';
import type { Selection } from 'react-aria-components';
import { usePathname } from 'next/navigation';
import { useRouter } from 'next/navigation';
import { type ReactNode, useEffect, useMemo, useRef } from 'react';

import { useEvent } from '@/app/event-context';
import { type EventStandingSummary, useEventStanding } from '@/app/event-standing-context';
import { useSession } from '@/app/session-context';
import { useTheme } from '@/app/theme-context';
import { EventStanding, EventStandingPlaceholder } from '@/components/layout/event-standing';
import { NotificationCenter } from '@/components/notifications';
import {
  IconButton,
  Link,
  Menu,
  MenuTrigger,
  NavigationLink,
  Progress,
  SkipLink,
  showToast,
  ToastRegion,
  Tooltip,
  TooltipTrigger,
  type MenuSectionConfig
} from '@/components/ui';
import { cx, focusRing } from '@/components/ui/styles';
import { challengeProgress, createChallengeExperience } from '@/lib/challenges';
import { publicDemoEventName } from '@/lib/events';

interface AppShellProps {
  children: ReactNode;
}

export interface EventTrailProgress {
  solved: number;
  total: number;
}

interface AppHeaderProps {
  actions?: ReactNode;
  appearance?: 'global' | 'workspace';
  brandLabel?: string;
  fallbackStanding?: EventStandingSummary | null;
  menuSections?: readonly MenuSectionConfig[];
  progress?: EventTrailProgress | null;
  status?: ReactNode;
}

interface NavigationItem {
  href: string;
  label: string;
}

const playerNavigation: readonly NavigationItem[] = [
  {
    href: '/overview',
    label: 'Overview'
  },
  {
    href: '/challenges',
    label: 'Challenges'
  },
  {
    href: '/scoreboard',
    label: 'Scoreboard'
  },
  {
    href: '/team',
    label: 'Team'
  }
];

function pathIsCurrent(pathname: string, href: string): boolean {
  return pathname === href || pathname.startsWith(`${href}/`);
}

function firstSelectedKey(keys: Selection): string | null {
  if (keys === 'all') {
    return null;
  }

  const key = keys.values().next().value;
  return key === undefined ? null : String(key);
}

export function AppHeader({
  actions,
  appearance = 'global',
  brandLabel = 'Kitsune',
  fallbackStanding = null,
  menuSections = [],
  progress = null,
  status
}: AppHeaderProps) {
  const pathname = usePathname();
  const { standing: liveStanding, status: standingStatus } = useEventStanding();
  const standing = liveStanding ?? fallbackStanding;
  const router = useRouter();
  const { can, isAuthenticated, logout } = useSession();
  const { isDark, setPreference } = useTheme();
  const navigation = [...playerNavigation];
  if (can('event_manage') || can('instance_manage')) {
    navigation.push({ href: '/admin', label: 'Admin' });
  }
  if (can('platform_manage')) {
    navigation.push({ href: '/docs', label: 'Docs' });
  }
  const mobileOptions = navigation.map((item) => ({
    href: item.href,
    id: item.href,
    label: item.label
  }));
  const selectedNavigationHref = navigation.find((item) =>
    pathIsCurrent(pathname, item.href)
  )?.href;

  return (
    <header
      className={
        appearance === 'workspace'
          ? 'kitsune-merged-header shrink-0 overflow-hidden rounded-md bg-surface-raised'
          : 'kitsune-global-header mx-3 mt-3 shrink-0 overflow-hidden rounded-md bg-surface-raised'
      }
    >
      <div className="flex min-h-16 w-full items-center gap-3 px-4">
        <div className="md:hidden">
          <MenuTrigger>
            <IconButton label="Open navigation">
              <MenuIcon aria-hidden className="size-5" />
            </IconButton>
            <Menu
              aria-label="Navigation"
              options={mobileOptions}
              sections={menuSections}
              selectedKeys={selectedNavigationHref ? [selectedNavigationHref] : []}
              selectionMode="single"
            />
          </MenuTrigger>
        </div>
        <Link
          className="min-w-0 truncate font-display text-lg font-semibold tracking-tight"
          href="/overview"
          tone="plain"
        >
          {appearance === 'workspace' ? (
            <h1 className="kitsune-optical-center m-0 truncate text-lg">{brandLabel}</h1>
          ) : (
            <span className="kitsune-optical-center">{brandLabel}</span>
          )}
        </Link>
        <nav aria-label="Primary" className="hidden items-center gap-1 md:flex">
          {navigation.map((item) => (
            <NavigationLink
              className="px-3"
              href={item.href}
              isCurrent={pathIsCurrent(pathname, item.href)}
              key={item.href}
            >
              {item.label}
            </NavigationLink>
          ))}
        </nav>
        <div className="flex min-w-0 flex-1 items-center justify-end gap-6">
          {status}
          {standing ? (
            <EventStanding standing={standing} />
          ) : standingStatus === 'loading' ? (
            <EventStandingPlaceholder />
          ) : null}
        </div>
        <div className="flex shrink-0 items-center gap-1">
          {actions}
          <NotificationCenter />
          <TooltipTrigger>
            <IconButton
              label={isDark ? 'Use light theme' : 'Use dark theme'}
              onPress={() => {
                setPreference(isDark ? 'light' : 'dark');
              }}
            >
              {isDark ? (
                <Sun aria-hidden className="size-4" />
              ) : (
                <Moon aria-hidden className="size-4" />
              )}
            </IconButton>
            <Tooltip>{isDark ? 'Use light theme' : 'Use dark theme'}</Tooltip>
          </TooltipTrigger>
          {isAuthenticated ? (
            <TooltipTrigger>
              <IconButton
                label="Sign out"
                onPress={() => {
                  void logout().then((signedOut) => {
                    if (signedOut) {
                      router.replace('/login');
                      router.refresh();
                      return;
                    }

                    showToast({
                      title: 'Sign out failed',
                      tone: 'danger'
                    });
                  });
                }}
              >
                <LogOut aria-hidden className="size-4" />
              </IconButton>
              <Tooltip>Sign out</Tooltip>
            </TooltipTrigger>
          ) : null}
        </div>
      </div>
      {progress ? (
        <Progress
          appearance="trail"
          label="Event solve progress"
          maxValue={Math.max(progress.total, 1)}
          value={progress.solved}
        />
      ) : null}
    </header>
  );
}

export function AppShell({ children }: AppShellProps) {
  const pathname = usePathname();
  const { challenges, events, selectEvent, selectedEvent } = useEvent();
  const { isAuthenticated, session } = useSession();
  const progress = useMemo(
    () => challengeProgress(challenges.map((challenge) => createChallengeExperience(challenge))),
    [challenges]
  );
  const isDemo = !isAuthenticated || !session;
  const isChallengeWorkspace = pathname === '/challenges';
  // Full-bleed routes are their own surface from the small breakpoint: no inset inside the card.
  const isFullBleed = pathname === '/scoreboard';
  const mainRef = useRef<HTMLElement>(null);

  // The content island owns scrolling and persists across routes, so each route starts at its top.
  useEffect(() => {
    if (mainRef.current) {
      mainRef.current.scrollTop = 0;
    }
  }, [pathname]);
  const eventName = isDemo ? publicDemoEventName : (selectedEvent?.name ?? 'Kitsune');
  const eventSections: readonly MenuSectionConfig[] =
    !isChallengeWorkspace && events.length > 1
      ? [
          {
            disallowEmptySelection: true,
            id: 'events',
            items: events.map((event) => ({ id: event.id, label: event.name })),
            label: 'Events',
            onSelectionChange: (keys: Selection) => {
              const eventId = firstSelectedKey(keys);

              if (eventId) {
                void selectEvent(eventId);
              }
            },
            selectedKeys: selectedEvent ? [selectedEvent.id] : [],
            selectionMode: 'single'
          }
        ]
      : [];

  return (
    <div className="kitsune-fixed-workspace fixed inset-0 flex flex-col overflow-hidden overscroll-none bg-surface text-text">
      <SkipLink href="#main-content" placement="global">
        Skip to content
      </SkipLink>
      <AppHeader
        brandLabel={eventName}
        menuSections={eventSections}
        progress={isDemo || !selectedEvent ? null : progress}
      />
      <main
        id="main-content"
        className={cx(
          'outline-none',
          // Clicking inside the card focuses it (tabIndex -1); only keyboard arrival shows the ring.
          focusRing,
          isChallengeWorkspace
            ? 'min-h-0 w-full flex-1 overflow-hidden p-3'
            : cx(
                'kitsune-scroll-region m-3 flex min-h-0 flex-1 flex-col overflow-y-auto overscroll-contain rounded-md bg-surface-raised p-4',
                isFullBleed ? 'sm:overflow-hidden sm:p-0' : 'sm:p-6 lg:p-8'
              )
        )}
        data-scroll-region={isChallengeWorkspace ? undefined : ''}
        ref={mainRef}
        tabIndex={-1}
      >
        {children}
      </main>
      <ToastRegion />
    </div>
  );
}
