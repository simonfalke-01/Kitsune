/** One ordered palette for every chart, sparkline, and series key. Lines are always solid. */
export const chartSeriesStrokeClasses = [
  'stroke-chart-series-1',
  'stroke-chart-series-2',
  'stroke-chart-series-3',
  'stroke-chart-series-4',
  'stroke-chart-series-5',
  'stroke-chart-series-6',
  'stroke-chart-series-7',
  'stroke-chart-series-8',
  'stroke-chart-series-9',
  'stroke-chart-series-10',
  'stroke-chart-series-11',
  'stroke-chart-series-12'
] as const;

export const chartSeriesFillClasses = [
  'bg-chart-series-1',
  'bg-chart-series-2',
  'bg-chart-series-3',
  'bg-chart-series-4',
  'bg-chart-series-5',
  'bg-chart-series-6',
  'bg-chart-series-7',
  'bg-chart-series-8',
  'bg-chart-series-9',
  'bg-chart-series-10',
  'bg-chart-series-11',
  'bg-chart-series-12'
] as const;

/** The number of series that stay visually distinct; charts show no more lines than this. */
export const chartSeriesCapacity = chartSeriesStrokeClasses.length;

export function chartSeriesStroke(tone: number): string {
  return (
    chartSeriesStrokeClasses[Math.abs(tone) % chartSeriesCapacity] ?? chartSeriesStrokeClasses[0]
  );
}

export function chartSeriesFill(tone: number): string {
  return chartSeriesFillClasses[Math.abs(tone) % chartSeriesCapacity] ?? chartSeriesFillClasses[0];
}
