import type { ReactNode } from 'react';

import { Breadcrumbs, type BreadcrumbItem } from '@/components/ui';

export interface PageHeaderProps {
  actions?: ReactNode;
  breadcrumbs?: readonly BreadcrumbItem[];
  /** One row of terse facts beneath the title, using the challenge header's metadata rhythm. */
  meta?: ReactNode;
  title: ReactNode;
}

/**
 * Route header shared with the challenge detail anatomy: display title, one muted facts row,
 * and trailing actions. Whitespace separates it from content; it draws no rule.
 */
export function PageHeader({ actions, breadcrumbs, meta, title }: PageHeaderProps) {
  return (
    <header className="grid gap-3">
      {breadcrumbs ? <Breadcrumbs items={breadcrumbs} /> : null}
      <div className="flex flex-wrap items-start justify-between gap-x-6 gap-y-3">
        <div className="grid min-w-0 gap-2">
          <h1 className="m-0 min-w-0 font-display text-xl font-semibold tracking-tight text-text">
            {title}
          </h1>
          {meta ? (
            <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-sm text-text-muted">
              {meta}
            </div>
          ) : null}
        </div>
        {actions ? <div className="flex flex-wrap items-center gap-2">{actions}</div> : null}
      </div>
    </header>
  );
}
