import type { Metadata } from 'next';

import { SubmissionAdminView } from './submission-admin-view';
import { getServerSubmissionAuditBootstrap } from '@/lib/api/server';

export const metadata: Metadata = {
  title: 'Submissions'
};

export default async function SubmissionAdminPage() {
  const bootstrap = await getServerSubmissionAuditBootstrap();

  return <SubmissionAdminView initialError={bootstrap.error} initialPage={bootstrap.page} />;
}
