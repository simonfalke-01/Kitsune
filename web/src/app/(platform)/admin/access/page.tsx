import type { Metadata } from 'next';

import { AccessAdminView } from './access-admin-view';
import { getServerAccessBootstrap } from '@/lib/api/server';

export const metadata: Metadata = {
  title: 'Access'
};

export default async function AccessAdminPage() {
  const bootstrap = await getServerAccessBootstrap();

  return (
    <AccessAdminView
      initialError={bootstrap.error}
      initialGrants={bootstrap.grants}
      initialPermissions={bootstrap.permissions}
      initialRoles={bootstrap.roles}
      initialUsers={bootstrap.users}
    />
  );
}
