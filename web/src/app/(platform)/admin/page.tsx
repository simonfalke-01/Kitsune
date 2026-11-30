import type { Metadata } from 'next';

import { AdminView } from './admin-view';
import { getServerAdminBootstrap } from '@/lib/api/server';

export const metadata: Metadata = {
  title: 'Live operations'
};

export default async function AdminPage() {
  const bootstrap = await getServerAdminBootstrap();

  return (
    <AdminView
      initialError={bootstrap.error}
      initialHealth={bootstrap.health}
      initialReadiness={bootstrap.readiness}
    />
  );
}
