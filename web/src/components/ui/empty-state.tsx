import type { HTMLAttributes, ReactNode } from 'react';

import { cx } from './styles';

export interface EmptyStateProps extends Omit<HTMLAttributes<HTMLDivElement>, 'title'> {
  action?: ReactNode;
  description?: ReactNode;
  title: ReactNode;
}

export function EmptyState({ action, className, description, title, ...props }: EmptyStateProps) {
  return (
    <div
      {...props}
      className={cx(
        'flex flex-col items-center justify-center gap-4 p-6 text-center',
        className
      )}
    >
      <div className="grid max-w-prose gap-2">
        <h3 className="m-0 font-display text-lg font-semibold text-text-muted">{title}</h3>
        {description ? <p className="m-0 text-sm text-text-muted">{description}</p> : null}
      </div>
      {action}
    </div>
  );
}

export interface WorkspacePlaceholderProps extends Omit<HTMLAttributes<HTMLDivElement>, 'title'> {
  title: ReactNode;
}

export function WorkspacePlaceholder({ className, title, ...props }: WorkspacePlaceholderProps) {
  return (
    <div {...props} className={cx('flex items-center justify-center p-6 text-center', className)}>
      <h3 className="m-0 font-display text-lg font-semibold text-text-muted">{title}</h3>
    </div>
  );
}
