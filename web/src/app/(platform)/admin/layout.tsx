import type { ReactNode } from 'react';

import { AdminNavigation } from './admin-navigation';

export default function AdminLayout({ children }: { children: ReactNode }) {
  return (
    <div className="flex flex-col gap-8 lg:flex-row lg:gap-12">
      <AdminNavigation />
      <div className="min-w-0 flex-1">{children}</div>
    </div>
  );
}
