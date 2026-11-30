import type { ScoreHistory, ScoreboardRow } from '@/lib/api/client';
import { challengeCategoryLabel, challengeCategoryTone } from '@/lib/challenges';
import type { ScoreboardMatrix } from '@/lib/scoreboard-matrix';
import {
  compactPlotInsets,
  createPlotBounds,
  createStepPath,
  extentDomain,
  plotSeries
} from '@/lib/visualization/geometry';
import { buildScoreHistorySeries } from '@/lib/visualization/score-history';

import { chartSeriesCapacity } from '../ui/chart/series-tones';

export interface ScoreboardImageOptions {
  eventName: string;
  history: ScoreHistory;
  includeGraph: boolean;
  includeHeader: boolean;
  includeMatrix: boolean;
  matrix: ScoreboardMatrix;
  rows: readonly ScoreboardRow[];
  /** Reads a semantic token so the image follows the active theme. */
  token: (name: string) => string;
}

const margin = 32;
const identityWidth = 480;
const columnWidth = 44;
const rowHeight = 48;
const titleHeight = 72;
const graphHeight = 192;
const labelBandHeight = 144;
const rankWidth = 40;
/** Room for the last slanted challenge name to finish inside the image. */
const labelOverhang = 96;

const podiumTokens: Readonly<Record<number, string>> = {
  1: '--podium-first',
  2: '--podium-second',
  3: '--podium-third'
};

export function scoreboardImageSize(options: ScoreboardImageOptions): {
  height: number;
  width: number;
} {
  const columns = options.includeMatrix ? options.matrix.challenges.length : 0;
  const bandHeight = Math.max(
    options.includeGraph ? graphHeight : 0,
    columns > 0 ? labelBandHeight : 0
  );

  return {
    height:
      margin * 2 +
      (options.includeHeader ? titleHeight : 0) +
      bandHeight +
      options.rows.length * rowHeight,
    width: margin * 2 + identityWidth + (columns > 0 ? columns * columnWidth + labelOverhang : 240)
  };
}

function truncate(context: CanvasRenderingContext2D, text: string, maxWidth: number): string {
  if (context.measureText(text).width <= maxWidth) {
    return text;
  }

  let end = text.length;

  while (end > 1 && context.measureText(`${text.slice(0, end)}…`).width > maxWidth) {
    end -= 1;
  }

  return `${text.slice(0, end)}…`;
}

const medalTokens: Readonly<Record<1 | 2 | 3, string>> = {
  1: '--medal-gold',
  2: '--medal-silver',
  3: '--medal-bronze'
};

/** A solved cell: a check ring, or a gold, silver, or bronze circle carrying its place. */
function drawSolveMark(
  context: CanvasRenderingContext2D,
  x: number,
  y: number,
  place: 1 | 2 | 3 | null,
  options: ScoreboardImageOptions
) {
  if (place) {
    context.fillStyle = options.token(medalTokens[place]);
    context.beginPath();
    context.arc(x, y, 9, 0, Math.PI * 2);
    context.fill();
    context.fillStyle = options.token('--on-medal');
    context.font = `700 11px ${options.token('--font-sans')}`;
    context.textAlign = 'center';
    context.textBaseline = 'middle';
    context.fillText(String(place), x, y + 0.5);
    return;
  }

  context.strokeStyle = options.token('--success');
  context.lineWidth = 1.5;
  context.beginPath();
  context.arc(x, y, 8, 0, Math.PI * 2);
  context.stroke();
  context.beginPath();
  context.moveTo(x - 3.5, y);
  context.lineTo(x - 1, y + 2.5);
  context.lineTo(x + 3.5, y - 2.5);
  context.stroke();
}

/** Draws the scoreboard in the product's layout: corner chart, slanted challenge names, ranked rows. */
export function drawScoreboardImage(
  context: CanvasRenderingContext2D,
  options: ScoreboardImageOptions
): void {
  const { height, width } = scoreboardImageSize(options);
  const fontSans = options.token('--font-sans');
  const fontDisplay = options.token('--font-display');
  const challenges = options.includeMatrix ? options.matrix.challenges : [];
  const bandHeight = Math.max(
    options.includeGraph ? graphHeight : 0,
    challenges.length > 0 ? labelBandHeight : 0
  );
  const matrixLeft = margin + identityWidth;
  let top = margin;

  context.fillStyle = options.token('--surface-raised');
  context.fillRect(0, 0, width, height);
  context.textBaseline = 'alphabetic';

  if (options.includeHeader) {
    context.fillStyle = options.token('--text');
    context.font = `600 28px ${fontDisplay}`;
    context.textAlign = 'left';
    context.fillText(
      truncate(context, options.eventName, width - margin * 2 - 240),
      margin,
      top + 32
    );
    context.fillStyle = options.token('--text-muted');
    context.font = `14px ${fontSans}`;
    context.textAlign = 'right';
    context.fillText(new Date().toLocaleString(), width - margin, top + 32);
    top += titleHeight;
  }

  if (bandHeight > 0) {
    context.fillStyle = options.token('--surface-sunken');
    context.fillRect(margin, top, width - margin * 2, bandHeight);
  }

  if (options.includeGraph) {
    const seriesIds = new Set(options.rows.map((row) => row.competitor_id));
    const series = buildScoreHistorySeries(
      options.history.series.filter((entry) => seriesIds.has(entry.competitor_id))
    )
      .slice(0, chartSeriesCapacity)
      .map((entry, index) => ({ ...entry, tone: index }));
    const plotBounds = createPlotBounds(identityWidth - 24, graphHeight - 24, compactPlotInsets);
    const bounds = {
      ...plotBounds,
      bottom: plotBounds.bottom + top + 12,
      left: plotBounds.left + margin + 12,
      right: plotBounds.right + margin + 12,
      top: plotBounds.top + top + 12
    };
    const model = plotSeries({
      bounds,
      series,
      xDomain: extentDomain(series.flatMap((entry) => entry.points.map((point) => point.x))),
      yDomain: extentDomain(
        series.flatMap((entry) => entry.points.map((point) => point.y)),
        { includeZero: true }
      )
    });

    context.strokeStyle = options.token('--chart-grid');
    context.lineWidth = 1;

    for (let index = 0; index <= 2; index += 1) {
      const y = bounds.top + (bounds.height / 2) * index;
      context.beginPath();
      context.moveTo(bounds.left, y);
      context.lineTo(bounds.right, y);
      context.stroke();
    }

    for (const entry of model.plottedSeries) {
      context.strokeStyle = options.token(
        `--chart-series-${(entry.tone % chartSeriesCapacity) + 1}`
      );
      context.lineWidth = 1.5;
      context.lineCap = 'round';
      context.lineJoin = 'round';
      context.stroke(new Path2D(createStepPath(entry.points)));
    }
  }

  challenges.forEach((challenge, index) => {
    const x = matrixLeft + index * columnWidth;
    const labelTop = top + bandHeight;

    context.save();
    context.translate(x + columnWidth / 2, labelTop - 48);
    context.rotate(-Math.PI / 4);
    context.textAlign = 'left';
    context.fillStyle = options.token('--text-muted');
    context.font = `12px ${fontSans}`;
    context.fillText(truncate(context, challenge.name, 132), 0, 0);
    context.restore();

    const tone = challengeCategoryTone(challenge.category);
    context.textAlign = 'left';
    context.fillStyle = options.token(`--category-${tone}-subtle`);
    context.fillRect(x, labelTop - 28, columnWidth, 16);
    context.fillStyle = options.token(`--category-${tone}-text`);
    context.font = `700 11px ${fontSans}`;
    context.fillText(String(challenge.points), x + 8, labelTop - 16);

    context.fillStyle = options.token(`--category-${tone}`);
    context.fillRect(x, labelTop - 2, columnWidth, 2);
  });

  // One category label per consecutive category run, spanning the run's columns.
  let runStart = 0;

  while (runStart < challenges.length) {
    const first = challenges[runStart];

    if (!first) {
      break;
    }

    const category = first.category;
    let runEnd = runStart;

    while (runEnd < challenges.length && challenges[runEnd]?.category === category) {
      runEnd += 1;
    }

    const tone = challengeCategoryTone(category);
    const x = matrixLeft + runStart * columnWidth;
    const labelTop = top + bandHeight;
    const span = (runEnd - runStart) * columnWidth;
    context.textAlign = 'left';
    context.fillStyle = options.token(`--category-${tone}-text`);
    context.font = `10px ${fontSans}`;
    context.fillRect(x + 8, labelTop - 12, 7, 7);
    context.fillText(
      truncate(context, challengeCategoryLabel(category), span - 26),
      x + 18,
      labelTop - 4
    );
    runStart = runEnd;
  }

  top += bandHeight;

  options.rows.forEach((row, index) => {
    const y = top + index * rowHeight;
    const baseline = y + rowHeight / 2;
    const solved = options.matrix.solvedByCompetitor.get(row.competitor_id);
    const bloods = options.matrix.bloodByCompetitor.get(row.competitor_id);

    if (index > 0) {
      context.fillStyle = options.token('--border-subtle');
      context.fillRect(margin, y, width - margin * 2, 1);
    }

    context.textBaseline = 'middle';
    context.textAlign = 'right';
    context.font = `600 15px ${fontSans}`;
    context.fillStyle = options.token(podiumTokens[row.rank] ?? '--text-muted');
    context.fillText(String(row.rank), margin + rankWidth - 8, baseline);

    context.textAlign = 'left';
    context.font = `500 15px ${fontSans}`;
    context.fillStyle = options.token('--text');
    context.fillText(
      truncate(context, row.name, identityWidth - rankWidth - 120),
      margin + rankWidth + 8,
      baseline
    );

    context.textAlign = 'right';
    context.font = `600 15px ${fontSans}`;
    context.fillText(row.score.toLocaleString(), matrixLeft - 16, baseline);

    challenges.forEach((challenge, column) => {
      if (solved?.has(challenge.id)) {
        drawSolveMark(
          context,
          matrixLeft + column * columnWidth + columnWidth / 2,
          baseline,
          bloods?.get(challenge.id) ?? null,
          options
        );
      }
    });
  });
}
