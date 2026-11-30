import type { Metadata } from 'next';

import { EventAdminView } from './event-admin-view';

export const metadata: Metadata = {
  title: 'Events'
};

export default function EventAdminPage() {
  return <EventAdminView />;
}
