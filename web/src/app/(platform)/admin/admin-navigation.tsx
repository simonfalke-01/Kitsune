'use client';

import { usePathname } from 'next/navigation';

import { useSession } from '../../session-context';
import { NavigationLink } from '@/components/ui';

interface AdminSection {
  href: string;
  label: string;
  permissions: readonly string[];
}

const adminGroups: readonly { label: string; sections: readonly AdminSection[] }[] = [
  {
    label: 'Event',
    sections: [
      { href: '/admin', label: 'Live', permissions: ['event_manage', 'instance_manage'] },
      { href: '/admin/events', label: 'Events', permissions: ['event_manage'] },
      { href: '/admin/challenges', label: 'Challenges', permissions: ['challenge_manage'] },
      { href: '/admin/announcements', label: 'Announcements', permissions: ['event_manage'] },
      { href: '/admin/submissions', label: 'Submissions', permissions: ['audit_read'] },
      { href: '/admin/reviews', label: 'Reviews', permissions: ['submission_manage'] }
    ]
  },
  {
    label: 'People',
    sections: [
      { href: '/admin/teams', label: 'Teams', permissions: ['team_manage'] },
      {
        href: '/admin/access',
        label: 'Access',
        permissions: ['identity_manage', 'platform_manage', 'team_manage']
      }
    ]
  },
  {
    label: 'Platform',
    sections: [
      { href: '/admin/automation', label: 'Automation', permissions: ['automation_manage'] },
      { href: '/admin/audit', label: 'Audit', permissions: ['audit_read'] },
      { href: '/admin/settings', label: 'Settings', permissions: ['identity_manage'] }
    ]
  }
];

function isCurrent(pathname: string, href: string): boolean {
  return href === '/admin'
    ? pathname === href
    : pathname === href || pathname.startsWith(`${href}/`);
}

/** Section navigation for operators: a rail on wide screens, one scrollable row below. */
export function AdminNavigation() {
  const pathname = usePathname();
  const { can } = useSession();
  const groups = adminGroups
    .map((group) => ({
      ...group,
      sections: group.sections.filter((section) => section.permissions.some(can))
    }))
    .filter((group) => group.sections.length > 0);

  if (groups.reduce((total, group) => total + group.sections.length, 0) < 2) {
    return null;
  }

  return (
    <nav
      aria-label="Administration"
      className="kitsune-scroll-region -mx-1 flex gap-1 overflow-x-auto px-1 lg:mx-0 lg:grid lg:w-sidebar lg:shrink-0 lg:content-start lg:gap-6 lg:overflow-visible lg:px-0"
    >
      {groups.map((group) => (
        <div className="flex gap-1 lg:grid lg:gap-1" key={group.label}>
          <span className="hidden px-3 pb-1 text-xs font-semibold text-text-subtle lg:block">
            {group.label}
          </span>
          {group.sections.map((section) => (
            <NavigationLink
              className="shrink-0"
              href={section.href}
              isCurrent={isCurrent(pathname, section.href)}
              key={section.href}
            >
              {section.label}
            </NavigationLink>
          ))}
        </div>
      ))}
    </nav>
  );
}
