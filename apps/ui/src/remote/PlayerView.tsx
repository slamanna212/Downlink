import { useQuery } from '@tanstack/react-query';
import {
  IconAlertTriangle,
  IconArrowsExchange,
  IconBadgeCc,
  IconCalendarTime,
  IconChevronDown,
  IconChevronRight,
  IconChevronUp,
  IconDialpad,
  IconHistory,
  IconInfoCircle,
  IconLanguage,
  IconLayoutGrid,
  IconLoader2,
  IconMaximize,
  IconMinimize,
  IconMinus,
  IconPlayerPauseFilled,
  IconPlayerPlayFilled,
  IconPlayerStop,
  IconPlus,
  IconRewindBackward10,
  IconRewindForward10,
  IconVolume,
  IconVolumeOff,
} from '@tabler/icons-react';
import { invoke } from '../api/ipc';
import { useChannel, useChannelProgrammes, useNowNextWindow } from '../api/queries';
import type { PlayerState, Programme } from '../api/types';
import { ChannelLogo } from '../components/ChannelLogo/ChannelLogo';
import { Icon, type TablerIcon } from '../components/Icon/Icon';
import { ProgrammeArt } from '../components/ProgrammeArt/ProgrammeArt';
import { Timeline as ChannelTimeline, TIMELINE_SPAN_SECONDS } from '../components/Timeline/Timeline';
import { episodeLine } from '../lib/episode';
import { t, type MessageKey } from '../lib/i18n';
import { isBehindLive } from '../lib/liveEdge';
import { bucketEpoch, formatClock, formatDuration, progress } from '../lib/time';
import { useNowEpoch } from '../lib/useNow';
import { trackLabel } from '../features/player/PlayerMenus';
import { send } from './connection';
import type { RemoteSnapshot } from './protocol';
import { ActionTile, useSheet } from './ui';
import classes from './Remote.module.css';

function phase(p: PlayerState): { icon: TablerIcon; label: MessageKey } {
  if (p.reconnecting || p.state === 'Resolving' || p.state === 'Connecting' || p.state === 'Buffering') return { icon: IconLoader2, label: 'remote.state.loading' };
  if (p.state === 'Playing') return { icon: IconPlayerPlayFilled, label: 'remote.state.playing' };
  if (p.state === 'Paused') return { icon: IconPlayerPauseFilled, label: 'remote.state.paused' };
  if (p.state === 'Failed') return { icon: IconAlertTriangle, label: 'remote.state.failed' };
  return { icon: IconPlayerStop, label: 'remote.state.idle' };
}

const pct = (n: number) => `${Math.max(0, Math.min(100, n * 100))}%`;

/** The seek bar: the live buffer/archive window, the file, or (not seekable) the programme's progress. */
function Timeline({ snap, prog, now }: { snap: RemoteSnapshot; prog: Programme | null; now: number }) {
  const p = snap.player;
  const tl = p.timeline;
  // Guide entries around the window (the bar splits at programme boundaries), refetched every 5 minutes.
  const center = bucketEpoch(tl?.playheadUtc ?? now);
  const programmes = useChannelProgrammes(tl ? p.channelId : null, center - TIMELINE_SPAN_SECONDS, center + TIMELINE_SPAN_SECONDS).data ?? [];
  const tap = (e: React.PointerEvent<HTMLDivElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    if (r.width > 0) send({ kind: 'seekFraction', fraction: (e.clientX - r.left) / r.width });
  };
  if (tl) {
    // The desktop player's bar: an hour of wall-clock time sliding under a fixed centre thumb, gliding
    // at real time between updates, so the thumb doesn't jump as the buffer fills and drains.
    const head = snap.surface?.pendingUtc ?? tl.playheadUtc;
    const behind = Math.max(0, tl.liveEdgeUtc - head);
    return (
      <div className={classes.timeline}>
        <div className={classes.tlRow}>
          <ChannelTimeline
            label={t('player.timeline')}
          timeline={tl}
          programmes={programmes}
          pendingUtc={snap.surface?.pendingUtc ?? null}
          disabled={!p.seekable}
          playing={p.state === 'Playing'}
            onSeekTo={(utc) => send({ kind: 'seekToUtc', utc })}
          />
        </div>
        <div className={classes.times}>
          <span>{formatClock(Math.round(head))}</span>
          {isBehindLive(behind, false) ? <span>−{formatDuration(behind)}</span> : <span data-live>{t('remote.guide.live')}</span>}
        </div>
      </div>
    );
  }
  const duration = p.duration ?? 0;
  if (p.seekable && duration > 0 && p.mode !== 'live') {
    const pos = p.position ?? 0;
    const buffered = Math.min(duration, p.buffered ?? 0);
    return (
      <div className={classes.timeline}>
        <div className={classes.bar} data-seekable onPointerUp={tap} role="slider" aria-label={t('player.seek')} aria-valuemin={0} aria-valuemax={Math.round(duration)} aria-valuenow={Math.round(pos)}>
          <div className={classes.track}>
            <div className={classes.trackBuffer} style={{ width: pct(buffered / duration) }} />
            <div className={classes.trackWatched} style={{ width: pct(pos / duration) }} />
          </div>
          <div className={classes.thumb} style={{ left: pct(pos / duration) }} />
        </div>
        <div className={classes.times}>
          <span>{formatDuration(pos)}</span>
          <span>{t('remote.remaining', { time: formatDuration(Math.max(0, duration - pos)) })}</span>
        </div>
      </div>
    );
  }
  if (!prog) return null;
  const f = progress(prog.startUtc, prog.endUtc, now);
  return (
    <div className={classes.timeline}>
      <div className={classes.bar}>
        <div className={classes.track}>
          <div className={classes.trackWatched} style={{ width: pct(f) }} />
        </div>
      </div>
      <div className={classes.times}>
        <span>{formatClock(prog.startUtc)}</span>
        <span>{formatClock(prog.endUtc)}</span>
      </div>
    </div>
  );
}

function StreamValue({ channelId }: { channelId: number }) {
  const q = useQuery({ queryKey: ['player', 'streams', channelId], queryFn: () => invoke('get_channel_streams', { channelId }), staleTime: 30_000 });
  const d = q.data;
  if (!d || d.sourceIndex == null) return null;
  const cur = d.streams.find((s) => s.index === d.sourceIndex! - 1);
  return <>{[t('remote.streamOf', { n: d.sourceIndex, total: d.sourceCount }), cur?.name].filter(Boolean).join(' · ')}</>;
}

export function PlayerView({ snap }: { snap: RemoteSnapshot }) {
  const open = useSheet((s) => s.open);
  const p = snap.player;
  const s = snap.surface;
  const now = useNowEpoch(15_000);
  const { data: channel } = useChannel(p.channelId);
  const ids = p.channelId != null ? [p.channelId] : [];
  const nn = useNowNextWindow(ids, `remote|${p.channelId}`);
  const idle = p.state === 'Idle' || p.state === 'Stopped';
  const catchup = p.mode === 'catchup';
  const vod = p.mode === 'vod' || p.mode === 'recording';
  const live = !catchup && !vod;
  const prog = catchup ? p.programme : (nn.data?.[0]?.now ?? null);
  const next = live ? (nn.data?.[0]?.next ?? null) : null;
  const paused = p.state === 'Paused';
  const st = phase(p);

  // Controls show only when they do something (as on screen). Off the player route, from the state.
  const canSkip = s?.canSkip ?? (p.seekable && (p.timeline != null || (vod && (p.duration ?? 0) > 0)));
  const canRestart = s?.canRestart ?? ((live || catchup) && channel != null ? true : vod && p.seekable && (p.position ?? 0) > 5);
  const showGoLive = s?.showGoLive ?? catchup;
  // Streams: on every live channel. If the account may not switch, the server refuses and the sheet says so.
  const canSwitchStream = p.mode === 'live' && p.channelId != null;
  const audio = p.tracks.filter((x) => x.kind === 'audio');
  const subs = p.tracks.filter((x) => x.kind === 'sub');
  const sub = subs.find((x) => x.selected);
  const aud = audio.find((x) => x.selected);

  const title = p.title ?? prog?.title ?? (channel ? t('player.noGuide') : t('remote.nothingPlaying'));
  const ep = !p.title && prog ? episodeLine(prog) : null;
  const nextLine = next ? t('remote.next', { time: formatClock(next.startUtc), title: next.title ?? '' }) : null;

  if (idle && p.channelId == null && !p.title) {
    return (
      <div className={classes.empty}>
        <span className={classes.emptyTitle}>{t('remote.nothingPlaying')}</span>
        <span className={classes.muted}>{t('remote.nothingPlaying.help')}</span>
        <div className={classes.emptyActions}>
          <button type="button" className={classes.wide} data-variant="filled" onClick={() => open('guide')}>
            <Icon icon={IconCalendarTime} size={20} />
            {t('remote.guide')}
          </button>
          <button type="button" className={classes.wide} onClick={() => open('keypad')}>
            <Icon icon={IconDialpad} size={20} />
            {t('remote.channelNumber')}
          </button>
        </div>
      </div>
    );
  }

  return (
    <>
      <div className={classes.hero}>
        <ProgrammeArt programmeId={prog?.id} channelId={p.channelId} className={classes.heroArt} fit="backdrop" />
        <div className={classes.heroScrim} />
        <div className={classes.statePill} role="status">
          <Icon icon={st.icon} filled={st.icon === IconPlayerPlayFilled || st.icon === IconPlayerPauseFilled} size={14} />
          <span>{t(st.label)}</span>
        </div>
        {channel && (
          <div className={classes.heroLogo}>
            <ChannelLogo channelId={channel.id} name={channel.name} src={channel.logo} size={[48, 48]} />
          </div>
        )}
      </div>

      <div className={classes.meta}>
        <div className={classes.metaTop}>
          {live && channel && (
            <span className={classes.badgeLive}>
              <span className={classes.liveDot} />
              {t('badge.live')}
            </span>
          )}
          {catchup && <span className={classes.badgeOutline}>{t('badge.catchup')}</span>}
          {p.mode === 'vod' && <span className={classes.badgeOutline}>{t('remote.badge.vod')}</span>}
          {p.mode === 'recording' && <span className={classes.badgeOutline}>{t('badge.rec')}</span>}
          {channel && <span>{channel.number != null ? `${channel.number} · ` : ''}{channel.name}</span>}
          {(channel?.quality === 'HD' || channel?.quality === 'FHD') && <span className={classes.badgeOutline}>{t('badge.hd')}</span>}
          {channel?.quality === '4K' && <span className={classes.badgeOutline}>{t('badge.4k')}</span>}
        </div>
        <h1 className={classes.title}>{title}</h1>
        {ep && <div className={classes.epLine}>{ep}</div>}
        {nextLine && <div className={classes.muted}>{nextLine}</div>}
      </div>

      <Timeline snap={snap} prog={prog} now={now} />

      <div className={classes.transport}>
        <div className={classes.transportSlot}>
          {canRestart && (
            <button type="button" className={classes.tbtn} aria-label={t('remote.startOver')} onClick={() => send({ kind: 'restart' })}>
              <Icon icon={IconHistory} size={24} />
            </button>
          )}
        </div>
        <div className={classes.transportSlot}>
          {canSkip && (
            <button type="button" className={classes.tbtn} aria-label={t('player.back10')} onClick={() => send({ kind: 'seekBy', seconds: -10 })}>
              <Icon icon={IconRewindBackward10} size={24} />
            </button>
          )}
        </div>
        <button type="button" className={classes.playBtn} aria-label={paused ? t('player.play') : t('player.pause')} disabled={idle} onClick={() => send({ kind: 'togglePause' })}>
          <Icon icon={paused || idle ? IconPlayerPlayFilled : IconPlayerPauseFilled} filled size={24} />
        </button>
        <div className={classes.transportSlot}>
          {canSkip && (
            <button type="button" className={classes.tbtn} aria-label={t('player.fwd10')} onClick={() => send({ kind: 'seekBy', seconds: 10 })}>
              <Icon icon={IconRewindForward10} size={24} />
            </button>
          )}
        </div>
        <div className={classes.transportSlot}>
          {showGoLive && (
            <button type="button" className={classes.liveBtn} aria-label={t('player.goLive')} onClick={() => send({ kind: 'goLive' })}>
              <span className={classes.liveDot} />
              {t('badge.live')}
            </button>
          )}
        </div>
      </div>

      {/* Channel up/down only means something with a channel playing (not for movies or recordings). */}
      <div className={classes.pads} data-no-ch={p.channelId == null || undefined}>
        {p.channelId != null && (
          <div className={classes.rocker}>
            <button type="button" className={classes.rockerBtn} aria-label={t('remote.chUp')} onClick={() => send({ kind: 'zap', dir: 1 })}>
              <Icon icon={IconChevronUp} size={24} />
            </button>
            <div className={`${classes.label} ${classes.rockerLabel}`}>{t('remote.ch')}</div>
            <button type="button" className={classes.rockerBtn} aria-label={t('remote.chDown')} onClick={() => send({ kind: 'zap', dir: -1 })}>
              <Icon icon={IconChevronDown} size={24} />
            </button>
          </div>
        )}
        <div className={classes.padStack}>
          <button type="button" className={classes.padBtn} onClick={() => open('guide')}>
            <Icon icon={IconCalendarTime} size={24} />
            <span>{t('remote.guide')}</span>
          </button>
          <button type="button" className={classes.padBtn} onClick={() => open('keypad')}>
            <Icon icon={IconDialpad} size={24} />
            <span>{t('remote.channelNumber')}</span>
          </button>
        </div>
        <div className={classes.rocker}>
          <button type="button" className={classes.rockerBtn} aria-label={t('remote.volUp')} onClick={() => send({ kind: 'volumeStep', delta: 5 })}>
            <Icon icon={IconPlus} size={24} />
          </button>
          <button type="button" className={classes.muteBtn} aria-pressed={p.muted} aria-label={p.muted ? t('player.unmute') : t('player.mute')} onClick={() => send({ kind: 'toggleMute' })}>
            <Icon icon={p.muted ? IconVolumeOff : IconVolume} size={20} />
            <span className={classes.volTrack}>
              <span className={classes.volFill} style={{ width: `${p.muted ? 0 : p.volume}%` }} />
            </span>
          </button>
          <button type="button" className={classes.rockerBtn} aria-label={t('remote.volDown')} onClick={() => send({ kind: 'volumeStep', delta: -5 })}>
            <Icon icon={IconMinus} size={24} />
          </button>
        </div>
      </div>

      {(subs.length > 0 || audio.length > 0 || (canSwitchStream && p.channelId != null)) && (
        <div className={classes.list}>
          {subs.length > 0 && (
            <button type="button" className={classes.listRow} onClick={() => open('subs')}>
              <Icon icon={IconBadgeCc} size={20} className={classes.listIcon} />
              <span className={classes.listLabel}>{t('remote.row.subtitles')}</span>
              <span className={classes.listValue}>{sub ? trackLabel(sub) : t('player.subtitlesOff')}</span>
              <Icon icon={IconChevronRight} size={16} className={classes.chev} />
            </button>
          )}
          {audio.length > 0 && (
            <button type="button" className={classes.listRow} onClick={() => open('audio')}>
              <Icon icon={IconLanguage} size={20} className={classes.listIcon} />
              <span className={classes.listLabel}>{t('remote.row.audio')}</span>
              <span className={classes.listValue}>{aud ? trackLabel(aud) : t('remote.row.none')}</span>
              <Icon icon={IconChevronRight} size={16} className={classes.chev} />
            </button>
          )}
          {canSwitchStream && p.channelId != null && (
            <button type="button" className={classes.listRow} onClick={() => open('stream')}>
              <Icon icon={IconArrowsExchange} size={20} className={classes.listIcon} />
              <span className={classes.listLabel}>{t('remote.row.stream')}</span>
              <span className={classes.listValue}>
                <StreamValue channelId={p.channelId} />
              </span>
              <Icon icon={IconChevronRight} size={16} className={classes.chev} />
            </button>
          )}
        </div>
      )}

      <div className={classes.actions}>
        <ActionTile icon={IconInfoCircle} label={t('remote.act.info')} pressed={s?.infoOpen ?? false} onClick={() => open('info')} />
        {snap.multiviewAvailable && live && p.channelId != null && (
          <ActionTile icon={IconLayoutGrid} label={t('remote.act.multiview')} onClick={() => send({ kind: 'openMultiview' })} />
        )}
        {canSwitchStream && <ActionTile icon={IconArrowsExchange} label={t('remote.act.streams')} onClick={() => open('stream')} />}
        <ActionTile icon={snap.fullscreen ? IconMinimize : IconMaximize} label={t('remote.act.fullscreen')} pressed={snap.fullscreen} onClick={() => send({ kind: 'setFullscreen', on: !snap.fullscreen })} />
      </div>
    </>
  );
}
