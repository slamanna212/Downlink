import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { IconArrowLeft, IconClock, IconPlayerPlayFilled, IconVolume } from '@tabler/icons-react';
import { invoke } from '../api/ipc';
import { useNowNextWindow } from '../api/queries';
import type { Channel, Movie, Recording, Series } from '../api/types';
import { ChannelLogo } from '../components/ChannelLogo/ChannelLogo';
import { Icon } from '../components/Icon/Icon';
import { resolveImg } from '../lib/dlimg';
import { episodeLine } from '../lib/episode';
import { t } from '../lib/i18n';
import { formatDateTime, formatDuration, formatRange, progress } from '../lib/time';
import { useNowEpoch } from '../lib/useNow';
import { act, showToast } from './connection';
import type { RemoteAction, RemoteSnapshot } from './protocol';
import { Sheet, useSheet } from './ui';
import classes from './Remote.module.css';

type Tab = 'live' | 'vod' | 'dvr';
const PAGE = 200;

function usePlay() {
  const close = useSheet((s) => s.close);
  return (action: RemoteAction, toast: string) => {
    close();
    act(action).then(
      () => showToast(toast),
      (e: { message: string }) => showToast(e.message),
    );
  };
}

function useLiveTab({ snap }: { snap: RemoteSnapshot }) {
  const play = usePlay();
  const now = useNowEpoch(30_000);
  // null = favorites, 0 = all channels, else a group id.
  const [group, setGroup] = useState<number | null>(null);
  const groups = useQuery({ queryKey: ['remote', 'groups'], queryFn: () => invoke('list_groups', {}), staleTime: 5 * 60_000 });
  const favourites = group === null;
  const list = useQuery({
    queryKey: ['remote', 'channels', group],
    queryFn: () => invoke('list_channels', { groupId: group && group > 0 ? group : null, favouritesOnly: favourites, limit: PAGE }),
    staleTime: 60_000,
  });
  const channels = list.data ?? [];
  const ids = channels.map((c) => c.id);
  const nn = useNowNextWindow(ids, `remote-guide|${group}`);
  const nowOf = (id: number) => nn.data?.find((x) => x.channelId === id)?.now ?? null;
  const playing = snap.player.mode === 'live' ? snap.player.channelId : null;
  const chips: { id: number | null; name: string; count?: number }[] = [
    { id: null, name: t('remote.guide.favorites') },
    { id: 0, name: t('remote.guide.all') },
    ...(groups.data ?? []).filter((g) => g.count > 0).map((g) => ({ id: g.id, name: g.name, count: g.count })),
  ];
  return {
    tools: (
      <div className={classes.chips}>
        {chips.map((c) => (
          <button key={String(c.id)} type="button" className={classes.chip} data-small data-on={group === c.id || undefined} onClick={() => setGroup(c.id)}>
            <span>{c.name}</span>
            {c.count != null && <span className={classes.chipCount}>{c.count}</span>}
          </button>
        ))}
      </div>
    ),
    body: (
      <div className={classes.guideList}>
        {list.isSuccess && channels.length === 0 && <div className={classes.muted}>{t('remote.guide.noChannels')}</div>}
        {channels.map((c: Channel) => {
          const p = nowOf(c.id);
          const on = c.id === playing;
          return (
            <button
              key={c.id}
              type="button"
              className={classes.chCard}
              data-on={on || undefined}
              onClick={() => play({ kind: 'playChannel', channelId: c.id }, t('remote.toast.tuned', { number: c.number ?? '', name: c.name }))}
            >
              <span className={classes.chLogo}>
                <ChannelLogo channelId={c.id} name={c.name} src={c.logo} size={[52, 52]} />
              </span>
              <span className={classes.chText}>
                <span className={classes.chName} data-on={on || undefined}>
                  <span className={`${classes.mono} ${classes.muted}`}>{c.number}</span>
                  <span>{c.name}</span>
                  {on && <Icon icon={IconVolume} size={16} className={classes.speaker} />}
                </span>
                <span className={classes.chProg}>{p?.title ?? t('channels.noGuide')}</span>
                {p && (
                  <span className={classes.chBar}>
                    <span className={classes.chTrack}>
                      <span style={{ width: `${progress(p.startUtc, p.endUtc, now) * 100}%` }} />
                    </span>
                    <span>{formatRange(p.startUtc, p.endUtc)}</span>
                  </span>
                )}
              </span>
            </button>
          );
        })}
      </div>
    ),
  };
}

function Poster({ src, pct, wide, children }: { src: string | null; pct?: number | null; wide?: boolean; children?: React.ReactNode }) {
  const url = resolveImg(src);
  return (
    <span className={classes.poster} data-wide={wide || undefined}>
      {url && <img className={classes.posterImg} src={url} alt="" loading="lazy" />}
      {children}
      {pct != null && pct > 0 && (
        <span className={classes.posterProgress}>
          <span style={{ width: `${Math.min(100, pct)}%` }} />
        </span>
      )}
    </span>
  );
}

function SeriesEpisodes({ series, onBack }: { series: Series; onBack: () => void }) {
  const play = usePlay();
  const detail = useQuery({ queryKey: ['remote', 'series', series.id], queryFn: () => invoke('get_series', { id: series.id }) });
  return (
    <>
      <div className={classes.backRow}>
        <button type="button" className={classes.smallBtn} aria-label={t('common.back')} onClick={onBack}>
          <Icon icon={IconArrowLeft} size={20} />
        </button>
        <span className={classes.switchText}>
          <span className={classes.sheetTitle}>{series.title}</span>
          <span className={classes.muted}>{t('remote.vod.episodes')}</span>
        </span>
      </div>
      {detail.data?.seasons.map((s) => (
        <div key={s.number} className={classes.railSection}>
          <div className={`${classes.label} ${classes.sectionHead}`}>
            <span>{t('remote.vod.season', { n: s.number })}</span>
          </div>
          {s.episodes.map((e) => (
            <button
              key={e.id}
              type="button"
              className={classes.mediaRow}
              onClick={() => play({ kind: 'playVod', vodKind: 'episode', id: e.id, resume: (e.resumeSecs ?? 0) > 0 }, t('remote.toast.playing', { title: e.title }))}
            >
              <Poster src={e.still ?? series.poster} wide pct={e.resumeSecs && e.durationSecs ? (e.resumeSecs / e.durationSecs) * 100 : null} />
              <span className={classes.mediaText}>
                <span>{e.number}. {e.title}</span>
                {e.durationSecs != null && <span className={classes.muted}>{formatDuration(e.durationSecs)}</span>}
              </span>
              <Icon icon={IconPlayerPlayFilled} filled size={16} className={classes.chev} />
            </button>
          ))}
        </div>
      ))}
    </>
  );
}

function useVodTab() {
  const play = usePlay();
  const [kind, setKind] = useState<'movie' | 'series'>('movie');
  const [cat, setCat] = useState<{ id: number; name: string; count: number } | null>(null);
  const [series, setSeries] = useState<Series | null>(null);
  const cats = useQuery({ queryKey: ['remote', 'vodCats', kind], queryFn: () => invoke('list_vod_categories', { kind, withCounts: true }), staleTime: 5 * 60_000 });
  const movies = useQuery({
    queryKey: ['remote', 'movies', cat?.id],
    queryFn: () => invoke('list_movies', { categoryId: cat?.id ?? null, limit: PAGE, compact: true }),
    enabled: kind === 'movie' && cat != null,
  });
  const shows = useQuery({
    queryKey: ['remote', 'series', 'list', cat?.id],
    queryFn: () => invoke('list_series', { categoryId: cat?.id ?? null, limit: PAGE, compact: true }),
    enabled: kind === 'series' && cat != null,
  });
  const tools = (
    <div className={classes.layouts} style={{ alignSelf: 'flex-start' }}>
      {(['movie', 'series'] as const).map((k) => (
        <button
          key={k}
          type="button"
          className={classes.layoutBtn}
          data-on={kind === k || undefined}
          onClick={() => {
            setKind(k);
            setCat(null);
            setSeries(null);
          }}
        >
          {k === 'movie' ? t('nav.movies') : t('nav.series')}
        </button>
      ))}
    </div>
  );
  if (series) return { tools, body: <div className={classes.guideList}><SeriesEpisodes series={series} onBack={() => setSeries(null)} /></div> };
  if (!cat) {
    return {
      tools,
      body: (
        <div className={classes.guideList}>
          {cats.isSuccess && cats.data.length === 0 && <div className={classes.muted}>{t('remote.vod.none')}</div>}
          <div className={classes.groupGrid}>
            {cats.data?.map((c) => (
              <button key={c.id} type="button" className={classes.groupTile} onClick={() => setCat(c)}>
                <span className={classes.groupText}>
                  <span>{c.name}</span>
                  <span className={classes.muted}>{t('remote.vod.titles', { n: c.count })}</span>
                </span>
              </button>
            ))}
          </div>
        </div>
      ),
    };
  }
  const items: (Movie | Series)[] = (kind === 'movie' ? movies.data?.items : shows.data?.items) ?? [];
  return {
    tools,
    body: (
      <div className={classes.guideList}>
        <div className={classes.backRow}>
          <button type="button" className={classes.smallBtn} aria-label={t('remote.vod.allGroups')} onClick={() => setCat(null)}>
            <Icon icon={IconArrowLeft} size={20} />
          </button>
          <span className={classes.switchText}>
            <span className={classes.sheetTitle}>{cat.name}</span>
            <span className={classes.muted}>{t('remote.vod.titles', { n: cat.count })}</span>
          </span>
        </div>
        {items.map((v) =>
          'durationSecs' in v ? (
            <button
              key={v.id}
              type="button"
              className={classes.mediaRow}
              onClick={() => play({ kind: 'playVod', vodKind: 'movie', id: v.id, resume: (v.resumeSecs ?? 0) > 0 }, t('remote.toast.playing', { title: v.title }))}
            >
              <Poster src={v.poster} pct={v.resumeSecs && v.durationSecs ? (v.resumeSecs / v.durationSecs) * 100 : null} />
              <span className={classes.mediaText}>
                <span>{v.title}</span>
                <span className={classes.muted}>{[v.year, v.durationSecs ? formatDuration(v.durationSecs) : null].filter(Boolean).join(' · ')}</span>
                {v.genres.length > 0 && <span className={classes.chProg}>{v.genres.slice(0, 3).join(', ')}</span>}
              </span>
              <Icon icon={IconPlayerPlayFilled} filled size={16} className={classes.chev} />
            </button>
          ) : (
            <button key={v.id} type="button" className={classes.mediaRow} onClick={() => setSeries(v)}>
              <Poster src={v.poster} />
              <span className={classes.mediaText}>
                <span>{v.title}</span>
                <span className={classes.muted}>{[v.year, t('vod.seasons', { count: v.seasonCount })].filter(Boolean).join(' · ')}</span>
                {v.genres.length > 0 && <span className={classes.chProg}>{v.genres.slice(0, 3).join(', ')}</span>}
              </span>
            </button>
          ),
        )}
      </div>
    ),
  };
}

function RecordingRow({ r, onPlay, live }: { r: Recording; onPlay?: () => void; live?: boolean }) {
  const now = useNowEpoch(30_000);
  const pct = live ? progress(r.startUtc, r.endUtc, now) * 100 : null;
  const ep = episodeLine({ season: r.season, episode: r.episode, subtitle: r.subtitle });
  return (
    <button type="button" className={classes.mediaRow} onClick={onPlay} disabled={!onPlay}>
      <Poster src={r.channelLogo} wide pct={pct}>
        {!r.channelLogo && <Icon icon={onPlay ? IconPlayerPlayFilled : IconClock} filled={!!onPlay} size={20} />}
        {live && (
          <span className={classes.recBadge}>
            <span className={classes.liveDot} />
            {t('badge.rec')}
          </span>
        )}
      </Poster>
      <span className={classes.mediaText}>
        <span>{r.title}</span>
        {ep && <span className={classes.chProg}>{ep}</span>}
        <span className={classes.muted}>{r.channelName} · {formatDateTime(r.startUtc)}</span>
      </span>
    </button>
  );
}

function useDvrTab() {
  const play = usePlay();
  const rec = useQuery({ queryKey: ['remote', 'recordings'], queryFn: () => invoke('list_recordings', {}), staleTime: 30_000 });
  const d = rec.data;
  const sections: { label: string; rows: Recording[]; live?: boolean; playable: boolean }[] = d
    ? [
        { label: t('remote.dvr.now'), rows: d.inProgress, live: true, playable: true },
        { label: t('remote.dvr.recorded'), rows: d.completed, playable: true },
        { label: t('remote.dvr.scheduled'), rows: d.upcoming, playable: false },
      ].filter((s) => s.rows.length > 0)
    : [];
  return {
    tools: null,
    body: (
      <div className={classes.guideList}>
        {rec.isSuccess && sections.length === 0 && <div className={classes.muted}>{t('remote.dvr.none')}</div>}
        {sections.map((s) => (
          <div key={s.label} className={classes.railSection}>
            <div className={`${classes.label} ${classes.sectionHead}`}>
              <span>{s.label}</span>
              <span>{s.rows.length}</span>
            </div>
            {s.rows.map((r) => (
              <RecordingRow
                key={r.id}
                r={r}
                live={s.live}
                onPlay={s.playable ? () => play({ kind: 'playRecording', id: r.id }, t('remote.toast.playing', { title: r.title })) : undefined}
              />
            ))}
          </div>
        ))}
      </div>
    ),
  };
}

function LiveSheet({ snap, tabs }: { snap: RemoteSnapshot; tabs: React.ReactNode }) {
  const { tools, body } = useLiveTab({ snap });
  return (
    <Sheet title={t('remote.guide')} tall tools={<>{tabs}{tools}</>}>
      {body}
    </Sheet>
  );
}

function VodSheet({ tabs }: { tabs: React.ReactNode }) {
  const { tools, body } = useVodTab();
  return (
    <Sheet title={t('remote.guide')} tall tools={<>{tabs}{tools}</>}>
      {body}
    </Sheet>
  );
}

function DvrSheet({ tabs }: { tabs: React.ReactNode }) {
  const { body } = useDvrTab();
  return (
    <Sheet title={t('remote.guide')} tall tools={tabs}>
      {body}
    </Sheet>
  );
}

/** Guide: live channels by group, VOD by group, and recordings. Picking something plays it on the computer. */
export function GuideSheet({ snap, hasDvr }: { snap: RemoteSnapshot; hasDvr: boolean }) {
  const [tab, setTab] = useState<Tab>('live');
  const tabsList: Tab[] = hasDvr ? ['live', 'vod', 'dvr'] : ['live', 'vod'];
  const tabs = (
    <div className={classes.segments} data-even style={{ margin: 0, ['--count' as string]: tabsList.length }}>
      {tabsList.map((x) => (
        <button key={x} type="button" className={classes.segment} data-on={tab === x || undefined} onClick={() => setTab(x)}>
          {t(`remote.guide.${x}`)}
        </button>
      ))}
    </div>
  );
  if (tab === 'vod') return <VodSheet tabs={tabs} />;
  if (tab === 'dvr') return <DvrSheet tabs={tabs} />;
  return <LiveSheet snap={snap} tabs={tabs} />;
}
