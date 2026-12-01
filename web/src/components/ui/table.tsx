'use client';

import type { ReactNode } from 'react';
import {
  Cell as ReactAriaCell,
  Column as ReactAriaColumn,
  Row as ReactAriaRow,
  Table as ReactAriaTable,
  TableBody as ReactAriaTableBody,
  TableHeader as ReactAriaTableHeader,
  composeRenderProps,
  type CellProps,
  type ColumnProps,
  type RowProps,
  type TableBodyProps,
  type TableHeaderProps,
  type TableProps as ReactAriaTableProps
} from 'react-aria-components';

import { cx, focusRing } from './styles';

const tableAppearances = {
  /** A bounded region inside a page. */
  bounded: 'rounded-lg border border-border-subtle',
  /** The table is the surface itself, edge to edge within its card. */
  flush: ''
} as const;

export interface TableProps extends ReactAriaTableProps {
  appearance?: keyof typeof tableAppearances;
  /**
   * A layer pinned across the top of the scroll owner's visible width, above sticky header and
   * leading cells. It precedes the table in reading order and occupies no layout space. The layer
   * ignores the pointer; its interactive children opt back in with `pointer-events-auto`.
   */
  corner?: ReactNode;
  wrapperClassName?: string;
  wrapperLabel?: string;
}

export function Table({
  appearance = 'bounded',
  className,
  corner,
  wrapperClassName,
  wrapperLabel = 'Scrollable data table',
  ...props
}: TableProps) {
  return (
    <div
      aria-label={wrapperLabel}
      className={cx('overflow-x-auto', tableAppearances[appearance], wrapperClassName)}
      data-scroll-region=""
      role="region"
      tabIndex={0}
    >
      {corner ? (
        <div className="sticky top-0 left-0 z-sticky-corner h-0 w-full">
          <div className="pointer-events-none absolute inset-x-0 top-0">{corner}</div>
        </div>
      ) : null}
      <ReactAriaTable
        {...props}
        className={composeRenderProps(className, (resolvedClassName) =>
          cx('w-full border-collapse text-left text-sm', resolvedClassName)
        )}
      />
    </div>
  );
}

export function TableHeader<T extends object>({ className, ...props }: TableHeaderProps<T>) {
  return (
    <ReactAriaTableHeader
      {...props}
      className={composeRenderProps(className, (resolvedClassName) =>
        cx('border-b border-border-subtle bg-surface-sunken', resolvedClassName)
      )}
    />
  );
}

const columnInsets = {
  default: 'kitsune-optical-py-2 px-3',
  /** The column draws its own geometry edge to edge, such as a slanted matrix header. */
  none: ''
} as const;

export interface TableColumnProps extends ColumnProps {
  inset?: keyof typeof columnInsets;
}

export function TableColumn({ className, inset = 'default', ...props }: TableColumnProps) {
  return (
    <ReactAriaColumn
      {...props}
      className={composeRenderProps(className, (resolvedClassName) =>
        cx(
          columnInsets[inset],
          'text-xs font-semibold tracking-wide text-text-muted',
          'outline-none',
          focusRing,
          resolvedClassName
        )
      )}
    />
  );
}

export interface TableBodyWithStatesProps<T extends object> extends TableBodyProps<T> {
  emptyState?: ReactNode;
  errorState?: ReactNode;
  isError?: boolean;
  isLoading?: boolean;
  loadingState?: ReactNode;
}

export function TableBody<T extends object>({
  className,
  emptyState = 'No rows yet',
  errorState = 'Could not load this table',
  isError = false,
  isLoading = false,
  loadingState = 'Loading rows',
  renderEmptyState,
  ...props
}: TableBodyWithStatesProps<T>) {
  let stateContent = emptyState;

  if (isLoading) {
    stateContent = loadingState;
  }

  if (isError) {
    stateContent = errorState;
  }

  return (
    <ReactAriaTableBody
      {...props}
      className={composeRenderProps(className, (resolvedClassName) =>
        cx('divide-y divide-border-subtle', resolvedClassName)
      )}
      renderEmptyState={
        renderEmptyState ??
        (() => <div className="p-6 text-center text-sm text-text-muted">{stateContent}</div>)
      }
    />
  );
}

export interface TableRowProps<T extends object> extends RowProps<T> {
  appearance?: 'interactive' | 'static';
}

export function TableRow<T extends object>({
  appearance = 'interactive',
  className,
  ...props
}: TableRowProps<T>) {
  return (
    <ReactAriaRow
      {...props}
      className={composeRenderProps(className, (resolvedClassName) =>
        cx(
          'outline-none transition-colors duration-fast ease-out-quart',
          appearance === 'interactive' && 'hover:bg-surface-hover selected:bg-accent-subtle',
          focusRing,
          resolvedClassName
        )
      )}
    />
  );
}

const cellInsets = {
  default: 'kitsune-optical-py-3 px-3',
  /** Keeps row rhythm but lets the column own its width, such as a matrix mark. */
  block: 'kitsune-optical-py-3'
} as const;

export interface TableCellProps extends CellProps {
  inset?: keyof typeof cellInsets;
}

export function TableCell({ className, inset = 'default', ...props }: TableCellProps) {
  return (
    <ReactAriaCell
      {...props}
      className={composeRenderProps(className, (resolvedClassName) =>
        cx(cellInsets[inset], 'text-text tabular-nums outline-none', focusRing, resolvedClassName)
      )}
    />
  );
}
