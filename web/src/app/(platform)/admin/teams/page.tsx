import type { Metadata } from 'next';

import { TeamAdminView } from './team-admin-view';
import { getServerTeamAdminBootstrap } from '@/lib/api/server';

export const metadata: Metadata = {
  title: 'Team administration'
};

export default async function TeamAdminPage() {
  const bootstrap = await getServerTeamAdminBootstrap();

  return <TeamAdminView initialError={bootstrap.error} initialTeams={bootstrap.teams} />;
}
