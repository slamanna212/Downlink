import { useMemo } from 'react';
import { useSettings } from '../api/queries';
import type { Genre, GuideBadge, GuideSettings, Programme } from '../api/types';
import type { MessageKey } from './i18n';

/** Genre buckets in core's priority order (`catalog::genre::Genre::ALL`). */
export const GENRES: readonly Genre[] = ['kids', 'sports', 'news', 'documentary', 'movie', 'educational', 'reality', 'music', 'scifi', 'drama', 'comedy'];

/** Buckets on until the user chooses (core's `Genre::DEFAULT_ON`). */
export const DEFAULT_GENRES: ReadonlySet<Genre> = new Set<Genre>(['sports', 'movie', 'kids', 'news']);

export const GUIDE_BADGES: readonly GuideBadge[] = ['live', 'new', 'premiere', 'finale', 'lastChance', 'repeat'];

export const GENRE_LABEL: Record<Genre, MessageKey> = {
  sports: 'genre.sports',
  movie: 'genre.movie',
  kids: 'genre.kids',
  news: 'genre.news',
  documentary: 'genre.documentary',
  educational: 'genre.educational',
  reality: 'genre.reality',
  music: 'genre.music',
  scifi: 'genre.scifi',
  drama: 'genre.drama',
  comedy: 'genre.comedy',
};

/** The CSS color of a genre token. */
export const genreToken = (g: Genre): string => `var(--dl-genre-${g})`;

/** Resolved guide preferences: what the guide, preview and details actually show. */
export interface GuidePrefs {
  showBadges: boolean;
  badges: Record<GuideBadge, boolean>;
  categoryColors: boolean;
  /** Color per enabled genre (a `var(--dl-genre-*)`); disabled genres are absent. */
  colors: Partial<Record<Genre, string>>;
}

export function resolveGuidePrefs(s: GuideSettings | undefined): GuidePrefs {
  const badges = Object.fromEntries(GUIDE_BADGES.map((b) => [b, s?.badges?.[b] ?? true])) as Record<GuideBadge, boolean>;
  const colors: Partial<Record<Genre, string>> = {};
  for (const g of GENRES) {
    const pref = s?.genres?.[g];
    if (pref?.enabled ?? DEFAULT_GENRES.has(g)) colors[g] = genreToken(pref?.color ?? g);
  }
  return { showBadges: s?.showBadges ?? true, badges, categoryColors: s?.categoryColors ?? true, colors };
}

export const DEFAULT_GUIDE_PREFS = resolveGuidePrefs(undefined);

/** Guide preferences from the settings (stable object while the settings are unchanged). */
export function useGuidePrefs(): GuidePrefs {
  const { data } = useSettings();
  const guide = data?.guide;
  return useMemo(() => resolveGuidePrefs(guide), [guide]);
}

/** The color to paint a programme with, or undefined. */
export function programmeColor(p: Pick<Programme, 'genre'>, prefs: GuidePrefs): string | undefined {
  return prefs.categoryColors && p.genre ? prefs.colors[p.genre] : undefined;
}

/** Programme badge kinds, in display order, that the settings allow. LIVE is the broadcast flag (a live
 *  event), not "airing now"; REPEAT never shows beside NEW (core already clears it then). */
export type ProgrammeBadge = 'live' | 'new' | 'premiere' | 'finale' | 'lastChance' | 'repeat';

export function programmeBadges(
  p: Pick<Programme, 'isLive' | 'isNew' | 'isPremiere' | 'isFinale' | 'isLastChance' | 'isRepeat'>,
  prefs: GuidePrefs,
  opts: { live?: boolean; repeat?: boolean } = {},
): ProgrammeBadge[] {
  if (!prefs.showBadges) return [];
  const out: ProgrammeBadge[] = [];
  const on = (b: GuideBadge, flag: boolean) => flag && prefs.badges[b] && out.push(b);
  if (opts.live ?? true) on('live', p.isLive);
  on('new', p.isNew);
  on('premiere', p.isPremiere);
  on('finale', p.isFinale);
  on('lastChance', p.isLastChance);
  if (opts.repeat ?? true) on('repeat', p.isRepeat && !p.isNew);
  return out;
}

/** How many badges fit on a guide block `w` px wide (the title keeps the rest). */
export function badgeFit(w: number): number {
  return w >= 300 ? 3 : w >= 220 ? 2 : w >= 140 ? 1 : 0;
}
