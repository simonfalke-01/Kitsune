import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { EmptyState, WorkspacePlaceholder } from './empty-state';

describe('EmptyState', () => {
  it('renders borderless so the empty state never draws its own container', () => {
    render(<EmptyState title="Nothing published" />);

    const title = screen.getByRole('heading', { name: 'Nothing published' });
    expect(title).toHaveClass('text-text-muted');
    expect(title.parentElement?.parentElement).not.toHaveClass('rounded-lg', 'border');
  });

  it('provides a quiet full-surface placeholder without a bounded container', () => {
    render(<WorkspacePlaceholder className="h-full" title="No challenge selected" />);

    const title = screen.getByRole('heading', { name: 'No challenge selected' });
    expect(title).toHaveClass('text-text-muted');
    expect(title.parentElement).toHaveClass(
      'flex',
      'h-full',
      'items-center',
      'justify-center',
      'text-center'
    );
    expect(title.parentElement).not.toHaveClass('rounded-lg', 'border');
  });
});
