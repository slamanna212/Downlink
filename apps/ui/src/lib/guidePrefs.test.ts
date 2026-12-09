import { describe, expect, it } from 'vitest';
import type { Programme } from '../api/types';
import { badgeFit, DEFAULT_GUIDE_PREFS, genreToken, programmeBadges, programmeColor, resolveGuidePrefs } from './guidePrefs';

const P = { isLive: false, isNew: false, isPremiere: false, isFinale: false, isLastChance: false, isRepeat: false } satisfies Partial<Programme>;

describe('guide prefs', () => {
  it('defaults: every badge on, four genres coloured in their own tokens', () => {
    expect(DEFAULT_GUIDE_PREFS.showBadges).toBe(true);
    expect(Object.values(DEFAULT_GUIDE_PREFS.badges).every(Boolean)).toBe(true);
    expect(DEFAULT_GUIDE_PREFS.categoryColors).toBe(true);
    expect(Object.keys(DEFAULT_GUIDE_PREFS.colors).sort()).toEqual(['kids', 'movie', 'news', 'sports']);
    expect(DEFAULT_GUIDE_PREFS.colors.sports).toBe('var(--dl-genre-sports)');
  });

  it('applies genre toggles and color swaps', () => {
    const p = resolveGuidePrefs({ genres: { sports: { enabled: false }, comedy: { enabled: true, color: 'music' }, news: { color: 'scifi' } } });
    expect(p.colors.sports).toBeUndefined();
    expect(p.colors.comedy).toBe(genreToken('music'));
    expect(p.colors.news).toBe(genreToken('scifi'));
  });

  it('colors only when the master switch is on and the genre enabled', () => {
    expect(programmeColor({ genre: 'kids' }, DEFAULT_GUIDE_PREFS)).toBe(genreToken('kids'));
    expect(programmeColor({ genre: null }, DEFAULT_GUIDE_PREFS)).toBeUndefined();
    expect(programmeColor({ genre: 'comedy' }, DEFAULT_GUIDE_PREFS)).toBeUndefined();
    expect(programmeColor({ genre: 'kids' }, resolveGuidePrefs({ categoryColors: false }))).toBeUndefined();
  });

  it('orders badges and respects toggles', () => {
    const all = { ...P, isLive: true, isNew: true, isPremiere: true, isFinale: true, isLastChance: true, isRepeat: true };
    expect(programmeBadges(all, DEFAULT_GUIDE_PREFS)).toEqual(['live', 'new', 'premiere', 'finale', 'lastChance']);
    expect(programmeBadges({ ...P, isRepeat: true }, DEFAULT_GUIDE_PREFS)).toEqual(['repeat']);
    expect(programmeBadges({ ...P, isRepeat: true }, DEFAULT_GUIDE_PREFS, { repeat: false })).toEqual([]);
    expect(programmeBadges(all, DEFAULT_GUIDE_PREFS, { live: false })[0]).toBe('new');
    expect(programmeBadges(all, resolveGuidePrefs({ badges: { new: false, live: false } }))).toEqual(['premiere', 'finale', 'lastChance']);
    expect(programmeBadges(all, resolveGuidePrefs({ showBadges: false }))).toEqual([]);
  });

  it('fits badges to the block width', () => {
    expect([100, 140, 219, 220, 299, 300, 900].map(badgeFit)).toEqual([0, 1, 1, 2, 2, 3, 3]);
  });
});
