import type { Meta, StoryObj } from '@storybook/react-vite';
import type { Programme } from '../../api/types';
import { GuideBlock } from './GuideBlock';
import { GENRES, resolveGuidePrefs } from '../../lib/guidePrefs';
import type { BlockState } from './guideModel';
import classes from './Guide.module.css';

const P: Programme = {
  id: 's:1', channelId: 1, startUtc: 1_700_000_000, endUtc: 1_700_003_600, title: 'Evening Bulletin', subtitle: null,
  description: null, season: null, episode: null, isNew: true, isLive: false, isPremiere: false, isFinale: false, isRepeat: false, isLastChance: false, rating: null, genre: null, isScheduled: false,
};

const meta: Meta<typeof GuideBlock> = { title: 'Guide/GuideBlock', component: GuideBlock };
export default meta;
type Story = StoryObj<typeof GuideBlock>;

const STATES: { state: BlockState; label: string; extra?: Partial<Programme> }[] = [
  { state: 'past-archive', label: 'Past, archive' },
  { state: 'past-none', label: 'Past, no archive (dashed)' },
  { state: 'now', label: 'Now (fill and bar)' },
  { state: 'future', label: 'Future' },
  { state: 'future', label: 'Scheduled to record', extra: { isScheduled: true } },
];

export const States: Story = {
  render: () => (
    <div style={{ display: 'grid', gap: 12, width: 420 }}>
      {STATES.map((s) => (
        <div key={s.label} style={{ position: 'relative', height: 64 }} data-demo-state>
          <GuideBlock p={{ ...P, ...s.extra, title: s.label }} row={0} state={s.state} x={0} y={0} w={420} h={64} pct={0.4} focused={false} tabbable={false} />
        </div>
      ))}
      <div style={{ position: 'relative', height: 64 }}>
        <GuideBlock p={{ ...P, title: 'Focused (tint, no ring)' }} row={0} state="future" x={0} y={0} w={420} h={64} pct={0} focused tabbable />
      </div>
      <span className={classes.blockTime}>Hover any block to see the hover fill.</span>
    </div>
  ),
};

/** Every genre bucket on, so each colour shows. */
const ALL_ON = resolveGuidePrefs({ genres: Object.fromEntries(GENRES.map((g) => [g, { enabled: true }])) });
const GENRE_STATES: { state: BlockState; focused?: boolean; label: string }[] = [
  { state: 'past-archive', label: 'past' },
  { state: 'now', label: 'now' },
  { state: 'future', label: 'future' },
  { state: 'future', focused: true, label: 'focused' },
];

/** Genre colour: stripe plus wash per state, for every bucket. */
export const Genres: Story = {
  render: () => (
    <div style={{ display: 'grid', gridTemplateColumns: 'repeat(4, 240px)', gap: 8 }}>
      {GENRES.flatMap((g) =>
        GENRE_STATES.map((s) => (
          <div key={`${g}-${s.label}`} style={{ position: 'relative', height: 64 }}>
            <GuideBlock p={{ ...P, genre: g, title: `${g} · ${s.label}` }} row={0} state={s.state} x={0} y={0} w={240} h={64} pct={0.4} focused={!!s.focused} tabbable={false} prefs={ALL_ON} />
          </div>
        )),
      )}
    </div>
  ),
};

/** Badges fit by width: 1 from 140 px, 2 from 220 px, 3 from 300 px. */
export const BadgeFit: Story = {
  render: () => (
    <div style={{ display: 'grid', gap: 12 }}>
      {[120, 160, 240, 420].map((w) => (
        <div key={w} style={{ position: 'relative', height: 64, width: w }}>
          <GuideBlock p={{ ...P, title: `${w} px`, isLive: true, isNew: true, isPremiere: true, genre: 'sports' }} row={0} state="future" x={0} y={0} w={w} h={64} pct={0} focused={false} tabbable={false} />
        </div>
      ))}
    </div>
  ),
};
