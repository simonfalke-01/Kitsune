import type { Metadata } from 'next';

import { ChallengeAdminView } from './challenge-admin-view';

export const metadata: Metadata = {
  title: 'Challenges'
};

export default function ChallengeAdminPage() {
  return <ChallengeAdminView />;
}
