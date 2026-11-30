import type { ReactNode } from 'react';

import { cx } from './styles';

export interface StatTileProps {
  className?: string;
  detail?: ReactNode;
  label: string;
  value: ReactNode;
}

export function StatTile({ className, detail, label, value }: StatTileProps) {
  return (
    <span className={cx('grid content-start gap-1', className)}>
      <span className="text-xs font-semibold tracking-wide text-text-muted">{label}</span>
      <strong className="text-lg font-semibold tabular-nums text-text">{value}</strong>
      {detail ? <span className="text-xs text-text-subtle">{detail}</span> : null}
    </span>
  );
}
