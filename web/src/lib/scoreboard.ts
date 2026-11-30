import type { ScoreboardRow } from './api/client';

export type ScoreboardViewKind = 'rankings' | 'matrix';
export type ScoreboardSortKind = 'rank' | 'score' | 'solves' | 'name';

export interface ScoreboardUrlState {
  divisionId: string | null;
  search: string;
  sort: ScoreboardSortKind;
  view: ScoreboardViewKind;
}

export const scoreboardViewOptions: readonly { id: ScoreboardViewKind; label: string }[] = [
  { id: 'rankings', label: 'Rankings' },
  { id: 'matrix', label: 'Matrix' }
];

export const scoreboardSortOptions: readonly { id: ScoreboardSortKind; label: string }[] = [
  { id: 'rank', label: 'Rank' },
  { id: 'score', label: 'Score' },
  { id: 'solves', label: 'Solves' },
  { id: 'name', label: 'Name' }
];

export function parseScoreboardView(value: string | null): ScoreboardViewKind {
  return value === 'matrix' ? 'matrix' : 'rankings';
}

export function parseScoreboardSort(value: string | null): ScoreboardSortKind {
  return value === 'score' || value === 'solves' || value === 'name' ? value : 'rank';
}

export function sortScoreboardRows(
  rows: readonly ScoreboardRow[],
  sort: ScoreboardSortKind
): ScoreboardRow[] {
  const sorted = [...rows];

  switch (sort) {
    case 'score':
      sorted.sort((left, right) => right.score - left.score || left.rank - right.rank);
      break;
    case 'solves':
      sorted.sort((left, right) => right.solves - left.solves || left.rank - right.rank);
      break;
    case 'name':
      sorted.sort((left, right) => left.name.localeCompare(right.name) || left.rank - right.rank);
      break;
    default:
      sorted.sort((left, right) => left.rank - right.rank);
  }

  return sorted;
}

export function scoreboardSearchIsActive(query: string): boolean {
  return query.trim().length >= 2;
}

export function filterScoreboardRows(
  rows: readonly ScoreboardRow[],
  query: string
): ScoreboardRow[] {
  const normalized = query.trim().toLocaleLowerCase();

  if (!scoreboardSearchIsActive(normalized)) {
    return [...rows];
  }

  return rows.filter((row) => {
    const kind = row.competitor_kind === 'team' ? 'team' : 'individual';
    return [row.name, kind].some((value) => value.toLocaleLowerCase().includes(normalized));
  });
}

export function parseScoreboardUrlState(searchParams: URLSearchParams): ScoreboardUrlState {
  const search = searchParams.get('search')?.trim() ?? '';
  const divisionId = searchParams.get('division')?.trim() || null;

  return {
    divisionId,
    search: scoreboardSearchIsActive(search) ? search : '',
    sort: parseScoreboardSort(searchParams.get('sort')),
    view: parseScoreboardView(searchParams.get('view'))
  };
}

export function competitorProfilePath(kind: string, competitorId: string): string {
  return `/competitors/${encodeURIComponent(kind)}/${encodeURIComponent(competitorId)}`;
}
