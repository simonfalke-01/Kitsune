import type { Metadata } from 'next';

import { AnnouncementAdminView } from './announcement-admin-view';

export const metadata: Metadata = {
  title: 'Announcements'
};

export default function AnnouncementAdminPage() {
  return <AnnouncementAdminView />;
}
