'use client';

import { Check } from 'lucide-react';
import {
  Header,
  Menu as ReactAriaMenu,
  MenuItem as ReactAriaMenuItem,
  MenuSection as ReactAriaMenuSection,
  MenuTrigger,
  Separator,
  type MenuProps as ReactAriaMenuProps
} from 'react-aria-components';

import { Popover } from './popover';
import { collectionItem, cx } from './styles';

export { MenuTrigger };

export interface MenuOption {
  href?: string;
  id: number | string;
  isDisabled?: boolean;
  label: string;
  onAction?: () => void;
}

export interface MenuSectionConfig extends Pick<
  ReactAriaMenuProps<MenuOption>,
  'disallowEmptySelection' | 'onSelectionChange' | 'selectedKeys' | 'selectionMode'
> {
  id: string;
  items: readonly MenuOption[];
  label: string;
}

export interface MenuProps extends Omit<ReactAriaMenuProps<MenuOption>, 'children' | 'items'> {
  emptyMessage?: string;
  options?: readonly MenuOption[];
  sections?: readonly MenuSectionConfig[];
}

function MenuItemRow({ option }: { option: MenuOption }) {
  return (
    <ReactAriaMenuItem
      className={collectionItem}
      href={option.href}
      id={option.id}
      isDisabled={option.isDisabled}
      onAction={option.onAction}
      textValue={option.label}
    >
      {({ isSelected }) => (
        <>
          <span className="min-w-0 flex-1 truncate">{option.label}</span>
          {isSelected ? <Check aria-hidden className="size-4 shrink-0" /> : null}
        </>
      )}
    </ReactAriaMenuItem>
  );
}

export function Menu({
  className,
  emptyMessage = 'No actions available',
  options,
  sections,
  ...props
}: MenuProps) {
  const flatOptions = options ?? [];
  const menuSections = sections ?? [];

  return (
    <Popover>
      <ReactAriaMenu
        {...props}
        className={cx(
          'grid min-w-menu gap-1 outline-none',
          typeof className === 'string' ? className : undefined
        )}
        renderEmptyState={() => (
          <div className="kitsune-optical-py-2 px-3 text-sm text-text-muted">{emptyMessage}</div>
        )}
      >
        {flatOptions.map((option) => (
          <MenuItemRow key={option.id} option={option} />
        ))}
        {menuSections.map((section) => (
          <ReactAriaMenuSection
            disallowEmptySelection={section.disallowEmptySelection}
            key={section.id}
            onSelectionChange={section.onSelectionChange}
            selectedKeys={section.selectedKeys}
            selectionMode={section.selectionMode}
          >
            <Header className="kitsune-optical-py-2 px-3 text-xs font-medium uppercase tracking-wide text-text-subtle">
              {section.label}
            </Header>
            <Separator className="mx-3 h-px border-0 bg-border-subtle" />
            {section.items.map((option) => (
              <MenuItemRow key={option.id} option={option} />
            ))}
          </ReactAriaMenuSection>
        ))}
      </ReactAriaMenu>
    </Popover>
  );
}
