'use client';

import type { Key } from 'react-aria-components';
import { ToggleButton, ToggleButtonGroup } from 'react-aria-components';

import { cx, focusRing } from './styles';

export interface SegmentedControlOption<Value extends Key> {
  id: Value;
  label: string;
}

export interface SegmentedControlProps<Value extends Key> {
  'aria-label': string;
  className?: string;
  onChange: (value: Value) => void;
  options: readonly SegmentedControlOption<Value>[];
  value: Value;
}

/** One visible choice among a few compact view modes. Never used for navigation or actions. */
export function SegmentedControl<Value extends Key>({
  className,
  onChange,
  options,
  value,
  ...props
}: SegmentedControlProps<Value>) {
  return (
    <ToggleButtonGroup
      aria-label={props['aria-label']}
      className={cx('inline-flex shrink-0 gap-1 rounded-md bg-surface-sunken p-1', className)}
      disallowEmptySelection
      onSelectionChange={(keys) => {
        const next = options.find((option) => keys.has(option.id));

        if (next) {
          onChange(next.id);
        }
      }}
      selectedKeys={[value]}
      selectionMode="single"
    >
      {options.map((option) => (
        <ToggleButton
          className={cx(
            'kitsune-optical-py-1 cursor-pointer rounded-sm px-3 text-sm font-medium text-text-muted outline-none',
            'transition-colors duration-fast ease-out-quart',
            'hover:text-text pressed:bg-surface-active',
            'selected:bg-surface-raised selected:text-text',
            focusRing
          )}
          id={option.id}
          key={String(option.id)}
        >
          {option.label}
        </ToggleButton>
      ))}
    </ToggleButtonGroup>
  );
}
