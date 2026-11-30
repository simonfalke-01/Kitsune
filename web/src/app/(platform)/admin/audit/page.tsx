import type { Metadata } from 'next';

import { AuditAdminView } from './audit-admin-view';
import { getServerAuditBootstrap } from '@/lib/api/server';

export const metadata: Metadata = {
  title: 'Audit'
};

export default async function AuditAdminPage() {
  const bootstrap = await getServerAuditBootstrap();

  return <AuditAdminView initialError={bootstrap.error} initialPage={bootstrap.page} />;
}
