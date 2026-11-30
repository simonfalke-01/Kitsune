import type { Metadata } from 'next';

import { EngagementReviewView } from './engagement-review-view';

export const metadata: Metadata = {
  title: 'Reviews'
};

export default function ReviewsPage() {
  return <EngagementReviewView />;
}
