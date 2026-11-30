'use client';

import { useMemo } from 'react';

import { chartSeriesCapacity, LineChart } from '@/components/ui';
import type { ScoreHistory } from '@/lib/api/client';
import { buildScoreHistorySeries, buildSparklineSeries } from '@/lib/visualization/score-history';

export const scoreHistoryWindows = [
  { duration: null, id: 'event', label: 'Full event' },
  { duration: 12 * 60 * 60_000, id: '12h', label: '12 hours' },
  { duration: 60 * 60_000, id: '1h', label: '1 hour' }
] as const;

export type ScoreHistoryWindowId = (typeof scoreHistoryWindows)[number]['id'];

interface ScoreHistoryChartProps {
  activeCompetitorId?: string | null;
  emphasizedCompetitorId?: string | null;
  eventStart?: string | null;
  height?: 'compact' | 'fill' | 'standard';
  history: ScoreHistory;
  onActiveCompetitorChange?: (competitorId: string | null) => void;
  /** Leading competitors drawn, capped at the number of distinguishable series colours. */
  seriesLimit?: number;
  stroke?: 'fine' | 'regular';
  windowId?: ScoreHistoryWindowId;
}

export function ScoreHistoryChart({
  activeCompetitorId,
  emphasizedCompetitorId,
  eventStart,
  height = 'standard',
  history,
  onActiveCompetitorChange,
  seriesLimit = 10,
  stroke = 'regular',
  windowId = 'event'
}: ScoreHistoryChartProps) {
  const limit = Math.min(seriesLimit, chartSeriesCapacity);
  const windowDuration =
    scoreHistoryWindows.find((option) => option.id === windowId)?.duration ?? null;
  const emphasizedSeries = useMemo(() => {
    return buildScoreHistorySeries(
      history.series.slice(0, limit),
      emphasizedCompetitorId ? new Set([emphasizedCompetitorId]) : new Set()
    );
  }, [emphasizedCompetitorId, history.series, limit]);
  const series = useMemo(() => {
    if (windowDuration === null) {
      return emphasizedSeries;
    }

    const latestTimestamp = Math.max(
      ...emphasizedSeries.flatMap((entry) => entry.points.map((point) => point.x)),
      0
    );

    return emphasizedSeries.map((entry) =>
      buildSparklineSeries(entry, latestTimestamp, windowDuration)
    );
  }, [emphasizedSeries, windowDuration]);
  const parsedEventStart = eventStart ? Date.parse(eventStart) : Number.NaN;
  const firstPoint = Math.min(
    ...series.flatMap((entry) => entry.points.map((point) => point.x)).filter(Number.isFinite)
  );
  const resolvedStart = Number.isFinite(parsedEventStart)
    ? parsedEventStart
    : Number.isFinite(firstPoint)
      ? firstPoint
      : undefined;

  return (
    <LineChart
      activeSeriesId={activeCompetitorId}
      appearance="bare"
      description="Running score totals for the leading competitors in this event."
      emptyDescription="Score changes will appear after the first accepted solve."
      emptyTitle="No score history"
      eventStart={resolvedStart}
      formatTooltip={(point) => (
        <>
          <strong className="truncate">{point.seriesLabel}</strong>
          <span className="tabular-nums">{point.y.toLocaleString()} points</span>
          <span className="text-xs text-text-muted">{new Date(point.x).toLocaleString()}</span>
        </>
      )}
      formatYValue={(value) => `${new Intl.NumberFormat().format(value)} pts`}
      height={height}
      interpolation="step"
      onActiveSeriesChange={onActiveCompetitorChange}
      series={series}
      showDataTable={false}
      showLegend={false}
      stroke={stroke}
      title="Score history"
    />
  );
}
