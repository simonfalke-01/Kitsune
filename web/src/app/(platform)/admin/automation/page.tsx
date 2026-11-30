import type { Metadata } from 'next';

import { AutomationAdminView } from './automation-admin-view';

export const metadata: Metadata = {
  title: 'Automation'
};

export default function AutomationAdminPage() {
  return <AutomationAdminView />;
}
