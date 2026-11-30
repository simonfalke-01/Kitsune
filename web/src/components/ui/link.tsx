'use client';

import { Link as ReactAriaLink, type LinkProps as ReactAriaLinkProps } from 'react-aria-components';

import { cx, focusRing, variantClass } from './styles';

const linkTones = {
  accent: 'text-accent-text underline hover:text-accent-hover',
  muted: 'text-text-muted underline hover:text-text',
  current: 'text-text underline',
  /** Object names in ledgers and the wordmark: the underline appears only on hover. */
  plain: 'text-text no-underline hover:underline'
} as const;

export type LinkTone = keyof typeof linkTones;

export interface LinkProps extends ReactAriaLinkProps {
  tone?: LinkTone;
}

export function linkClassName(className: LinkProps['className'], tone: LinkTone) {
  return cx(
    'rounded-sm font-medium decoration-border-strong',
    'underline-offset-4 outline-none transition-colors',
    'duration-fast ease-out-quart disabled:text-text-subtle',
    focusRing,
    variantClass(linkTones, tone),
    typeof className === 'string' ? className : undefined
  );
}

export function Link({ className, tone = 'accent', ...props }: LinkProps) {
  return <ReactAriaLink {...props} className={linkClassName(className, tone)} />;
}
