import { memo } from 'react';
import { IconHistory } from '@tabler/icons-react';
import type { Programme } from '../../api/types';
import { dl } from '../../theme';
import { t } from '../../lib/i18n';
import { formatRange } from '../../lib/time';
import { episodeCode } from '../../lib/episode';
import { badgeFit, DEFAULT_GUIDE_PREFS, programmeBadges, programmeColor, type GuidePrefs, type ProgrammeBadge } from '../../lib/guidePrefs';
import type { MessageKey } from '../../lib/i18n';
import type { BlockState } from './guideModel';
import classes from './Guide.module.css';

export interface GuideBlockProps {
  p: Programme;
  row: number;
  state: BlockState;
  x: number;
  y: number;
  w: number;
  h: number;
  /** 0..1, only for `now` blocks. */
  pct: number;
  focused: boolean;
  tabbable: boolean;
  channelName?: string;
  /** Badge and genre-color settings; one shared object, so memoization holds. */
  prefs?: GuidePrefs;
}

const TAG_LABEL: Record<ProgrammeBadge, MessageKey> = {
  live: 'badge.live',
  new: 'badge.new',
  premiere: 'badge.premiere',
  finale: 'badge.finale',
  lastChance: 'badge.lastChance',
  repeat: 'badge.repeat',
};

/** One programme block. Memoised: scrolling never re-renders blocks that stay on screen. */
export const GuideBlock = memo(function GuideBlock({ p, row, state, x, y, w, h, pct, focused, tabbable, channelName, prefs = DEFAULT_GUIDE_PREFS }: GuideBlockProps) {
  const code = episodeCode(p);
  const color = programmeColor(p, prefs);
  // Blocks stay quiet: REPEAT shows in the preview and details only.
  const tags = programmeBadges(p, prefs, { repeat: false }).slice(0, badgeFit(w));
  return (
    <div
      className={classes.block}
      role="gridcell"
      aria-description={[channelName, p.subtitle].filter(Boolean).join(', ') || undefined}
      aria-disabled={state === 'past-none' || undefined}
      aria-selected={focused}
      tabIndex={tabbable ? 0 : -1}
      data-pid={p.id}
      data-row={row}
      data-state={state}
      data-focused={focused || undefined}
      data-genre={color ? p.genre : undefined}
      style={{ left: x, top: y, width: w, height: h, ['--bend' as string]: `${x + w}px`, ['--g' as string]: color }}
    >
      <div className={classes.face}>
        {state === 'now' && <div className={classes.fill} style={{ width: `${pct * 100}%` }} />}
        <div className={classes.inner}>
          <div className={classes.blockTitle}>
            {state === 'past-archive' && (
              <span className={classes.histIcon}>
                <IconHistory size={14} stroke={dl.iconStroke} aria-hidden />
              </span>
            )}
            <span className={classes.blockTitleText}>{p.title}</span>
            {p.isScheduled && <span className={classes.recDot} role="img" aria-label="Scheduled to record" />}
            {tags.map((b) => (
              <span key={b} className={classes.tag} data-tag={b}>
                {t(TAG_LABEL[b])}
              </span>
            ))}
          </div>
          {p.description && <div className={classes.blockDesc}>{p.description}</div>}
          <div className={classes.blockTime}>
            {code && w > 150 && <span className={classes.blockCode}>{code}</span>}
            {formatRange(p.startUtc, p.endUtc)}
          </div>
        </div>
        {state === 'now' && <div className={classes.bar} style={{ width: `${pct * 100}%` }} />}
      </div>
    </div>
  );
});
