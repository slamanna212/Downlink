import { useState } from 'react';
import { TextInput } from '@mantine/core';
import { useQuery } from '@tanstack/react-query';
import {
  IconArrowBackUp,
  IconArrowBigUpLine,
  IconArrowsExchange,
  IconCheck,
  IconDeviceFloppy,
  IconDeviceTv,
  IconHeadphones,
  IconLayoutDashboard,
  IconLayoutGrid,
  IconLayoutSidebarRight,
  IconMaximize,
  IconPictureInPicture,
  IconPlus,
  IconReplace,
  IconSearch,
  IconTrophy,
  IconVolume,
  IconX,
} from '@tabler/icons-react';
import { invoke } from '../api/ipc';
import { useChannel, useNowNextWindow } from '../api/queries';
import type { Channel, MultiviewTile, Programme } from '../api/types';
import { ChannelLogo } from '../components/ChannelLogo/ChannelLogo';
import { Icon, type TablerIcon } from '../components/Icon/Icon';
import { ProgrammeArt } from '../components/ProgrammeArt/ProgrammeArt';
import { t, type MessageKey } from '../lib/i18n';
import { formatRange, progress } from '../lib/time';
import { useNowEpoch } from '../lib/useNow';
import { layoutFor, type LayoutStyle } from '../features/multiview/layout';
import { act, send, showToast } from './connection';
import type { CenterState, RemoteSnapshot, WallState } from './protocol';
import { ActionTile, Sheet, SwitchRow, useSheet } from './ui';
import classes from './Remote.module.css';

const LAYOUTS: { style: LayoutStyle; icon: TablerIcon; label: MessageKey; full: MessageKey; needs: MessageKey }[] = [
  { style: 'featured', icon: IconLayoutSidebarRight, label: 'multiview.layout.featured.short', full: 'multiview.layout.featured', needs: 'multiview.layout.featuredNeeds' },
  { style: 'grid', icon: IconLayoutGrid, label: 'multiview.layout.grid.short', full: 'multiview.layout.grid', needs: 'multiview.layout.grid' },
  { style: 'pip', icon: IconPictureInPicture, label: 'multiview.layout.pip.short', full: 'multiview.layout.pip', needs: 'multiview.layout.pipNeeds' },
];

const fail = (e: { message: string }) => showToast(e.message);

/** Current programme per channel, for a set of channels. */
function useNowOf(ids: number[]): (id: number) => Programme | null {
  const nn = useNowNextWindow(ids, `remote-wall|${ids.join(',')}`);
  return (id) => nn.data?.find((x) => x.channelId === id)?.now ?? null;
}

const tilesInOrder = (wall: WallState): MultiviewTile[] => {
  const bySlot = new Map(wall.tiles.map((x) => [x.slot, x]));
  return wall.order.map((s) => bySlot.get(s)).filter((x): x is MultiviewTile => !!x);
};

const channelLine = (ch: Channel | undefined) => (ch ? `${ch.number != null ? `${ch.number} · ` : ''}${ch.name}` : '');

/** The wall map: tiles where they sit on screen; tap one to focus it (on screen too). */
function WallMap({ wall }: { wall: WallState }) {
  const now = useNowEpoch(30_000);
  const tiles = tilesInOrder(wall);
  const spec = layoutFor(tiles.length, wall.style);
  const nowOf = useNowOf(tiles.map((x) => x.channelId));
  return (
    <div className={classes.wall} style={{ gridTemplateColumns: spec.gridTemplateColumns, gridTemplateRows: spec.gridTemplateRows }}>
      {tiles.map((tile, i) => {
        const a = spec.areas[i];
        const p = nowOf(tile.channelId);
        return (
          <WallTile
            key={tile.slot}
            tile={tile}
            position={i}
            focused={tile.slot === wall.focused}
            audible={tile.slot === wall.audible}
            floating={a?.floating ?? false}
            style={a && !a.floating ? { gridColumn: a.gridColumn, gridRow: a.gridRow } : undefined}
            programmeId={p?.id ?? null}
            title={p?.title ?? null}
            pct={p ? progress(p.startUtc, p.endUtc, now) : null}
          />
        );
      })}
    </div>
  );
}

function WallTile(props: { tile: MultiviewTile; position: number; focused: boolean; audible: boolean; floating: boolean; style?: React.CSSProperties; programmeId: string | null; title: string | null; pct: number | null }) {
  const { tile, position, focused, audible, floating, style, programmeId, title, pct } = props;
  const { data: ch } = useChannel(tile.channelId);
  return (
    <button
      type="button"
      className={classes.tile}
      style={style}
      data-focused={focused || undefined}
      data-floating={floating || undefined}
      aria-pressed={focused}
      aria-label={t('multiview.tileLabel', { n: position + 1, name: ch?.name ?? '' })}
      onClick={() => send({ kind: 'wall', op: { op: 'focus', slot: tile.slot } })}
    >
      <ProgrammeArt programmeId={programmeId} channelId={tile.channelId} className={classes.tileArt} />
      <span className={classes.tileScrim} />
      <span className={classes.tilePill}>
        {ch?.number != null && <span className={`${classes.mono} ${classes.tileNum}`}>{ch.number}</span>}
        <span className={classes.tileName}>{ch?.name}</span>
      </span>
      {audible && (
        <span className={classes.tileAudio}>
          <Icon icon={IconVolume} size={14} />
          {t('multiview.audio')}
        </span>
      )}
      {title && <span className={classes.tileProg}>{title}</span>}
      {pct != null && (
        <span className={classes.tileProgress}>
          <span style={{ width: `${pct * 100}%` }} />
        </span>
      )}
    </button>
  );
}

/** The focused tile and what can be done with it. */
function FocusCard({ wall }: { wall: WallState }) {
  const openPicker = useSheet((s) => s.openPicker);
  const tile = wall.tiles.find((x) => x.slot === wall.focused) ?? wall.tiles[0];
  const { data: ch } = useChannel(tile?.channelId ?? null);
  const nowOf = useNowOf(tile ? [tile.channelId] : []);
  if (!tile) return null;
  const p = nowOf(tile.channelId);
  const slot = tile.slot;
  // "Make main" only reorders the wall, so the main tile is the first in order, not slot 0. Slot 0
  // (the main player's stream) still can't be removed, wherever it sits.
  const position = wall.order.indexOf(slot);
  const main = position <= 0;
  return (
    <div className={classes.card}>
      <div className={classes.selRow}>
        <span className={classes.selLogo}>{ch && <ChannelLogo channelId={ch.id} name={ch.name} src={ch.logo} size={[44, 44]} />}</span>
        <span className={classes.selText}>
          <span className={classes.label}>{main ? t('remote.wall.mainSlot') : t('remote.wall.slot', { n: position + 1 })}</span>
          <span className={`${classes.listLabel} ${classes.ellipsis}`}>{channelLine(ch)}</span>
          {p && <span className={`${classes.muted} ${classes.ellipsis}`}>{[p.title, formatRange(p.startUtc, p.endUtc)].filter(Boolean).join(' · ')}</span>}
        </span>
      </div>
      <div className={classes.tileActions}>
        <ActionTile className={classes.tileAction} icon={IconHeadphones} label={t('remote.wall.listen')} pressed={wall.audible === slot} onClick={() => send({ kind: 'wall', op: { op: 'listen', slot } })} />
        {!main && <ActionTile className={classes.tileAction} icon={IconArrowBigUpLine} label={t('remote.wall.makeMain')} onClick={() => send({ kind: 'wall', op: { op: 'makeMain', slot } })} />}
        <ActionTile className={classes.tileAction} icon={IconMaximize} label={t('remote.wall.fullScreen')} onClick={() => send({ kind: 'wall', op: { op: 'fullScreen', slot } })} />
        <ActionTile className={classes.tileAction} icon={IconReplace} label={t('remote.wall.replace')} onClick={() => openPicker({ mode: 'replace', slot })} />
        {slot !== 0 && <ActionTile className={classes.tileAction} icon={IconX} label={t('remote.wall.remove')} danger onClick={() => send({ kind: 'wall', op: { op: 'remove', slot } })} />}
      </div>
    </div>
  );
}

function CenterChips({ snap }: { snap: RemoteSnapshot }) {
  const centers = useQuery({ queryKey: ['remote', 'centers'], queryFn: () => invoke('command_centers_list', {}), staleTime: 30_000 });
  const current = snap.view === 'command' ? (snap.center?.id ?? null) : null;
  const pick = (id: number | 'sports') => {
    if (id === current) return;
    act({ kind: 'openCenter', id }).catch(fail);
  };
  return (
    <div className={classes.chips} role="tablist">
      <button type="button" role="tab" aria-selected={current === 'sports'} className={classes.chip} data-on={current === 'sports' || undefined} onClick={() => pick('sports')}>
        <Icon icon={IconTrophy} size={16} />
        <span>{t('remote.command.sports')}</span>
      </button>
      {centers.data?.map((c) => (
        <button key={c.id} type="button" role="tab" aria-selected={current === c.id} className={classes.chip} data-on={current === c.id || undefined} onClick={() => pick(c.id)}>
          <Icon icon={IconLayoutDashboard} size={16} />
          <span>{c.name}</span>
        </button>
      ))}
    </div>
  );
}

/** One channel row in the command center lists. */
function RailRow({ channelId, focused, onFocus, children }: { channelId: number; focused?: boolean; onFocus?: () => void; children: React.ReactNode }) {
  const { data: ch } = useChannel(channelId);
  const nowOf = useNowOf([channelId]);
  const p = nowOf(channelId);
  const body = (
    <>
      <span className={classes.selLogo}>{ch && <ChannelLogo channelId={ch.id} name={ch.name} src={ch.logo} size={[44, 44]} />}</span>
      <span className={classes.railText}>
        <span className={`${classes.listLabel} ${classes.ellipsis}`}>{p?.title ?? ch?.name}</span>
        <span className={classes.railMeta}>
          {p && (
            <span className={classes.badgeLive}>
              <span className={classes.liveDot} />
              {t('badge.live')}
            </span>
          )}
          <span className={classes.ellipsis}>{channelLine(ch)}</span>
        </span>
      </span>
    </>
  );
  return (
    <div className={classes.railRow} data-on={focused || undefined}>
      {onFocus ? (
        <button type="button" className={classes.railMain} onClick={onFocus}>
          {body}
        </button>
      ) : (
        <div className={classes.railMain}>{body}</div>
      )}
      {children}
    </div>
  );
}

function SmallAction({ icon, label, onClick, on, danger }: { icon: TablerIcon; label: string; onClick: () => void; on?: boolean; danger?: boolean }) {
  return (
    <button type="button" className={classes.smallBtn} aria-label={label} aria-pressed={on} data-danger={danger || undefined} onClick={onClick}>
      <Icon icon={icon} size={20} />
    </button>
  );
}

/** Command center lists: what's on the wall, and the center's channels that aren't. */
function CenterLists({ wall, center }: { wall: WallState; center: CenterState }) {
  const tiles = tilesInOrder(wall);
  return (
    <>
      <div className={classes.railSection}>
        <div className={`${classes.label} ${classes.sectionHead}`}>
          <span>{t('remote.command.onScreen')}</span>
          <span>{tiles.length}</span>
        </div>
        {tiles.map((tile) => (
          <RailRow key={tile.slot} channelId={tile.channelId} focused={tile.slot === wall.focused} onFocus={() => send({ kind: 'wall', op: { op: 'focus', slot: tile.slot } })}>
            <SmallAction icon={IconHeadphones} label={t('remote.wall.listen')} on={wall.audible === tile.slot} onClick={() => send({ kind: 'wall', op: { op: 'listen', slot: tile.slot } })} />
            {tile.slot !== 0 && <SmallAction icon={IconX} label={t('remote.wall.remove')} danger onClick={() => send({ kind: 'wall', op: { op: 'remove', slot: tile.slot } })} />}
          </RailRow>
        ))}
      </div>
      {center.id !== 'sports' && (
        <div className={classes.railSection}>
          <div className={`${classes.label} ${classes.sectionHead}`}>
            <span>{t('remote.command.notOnScreen')}</span>
            <span>{center.overflow.length}</span>
          </div>
          {center.overflow.length === 0 && <span className={classes.muted}>{t('remote.command.notOnScreen.empty')}</span>}
          {center.overflow.map((id) => (
            <RailRow key={id} channelId={id}>
              <SmallAction icon={IconArrowsExchange} label={t('remote.command.swap')} onClick={() => act({ kind: 'center', op: { op: 'swap', channelId: id } }).catch(fail)} />
              {center.canAdd && <SmallAction icon={IconPlus} label={t('multiview.add')} onClick={() => act({ kind: 'center', op: { op: 'add', channelId: id } }).catch(fail)} />}
            </RailRow>
          ))}
        </div>
      )}
    </>
  );
}

export function WallView({ snap, tab }: { snap: RemoteSnapshot; tab: 'multiview' | 'command' }) {
  const open = useSheet((s) => s.open);
  const openPicker = useSheet((s) => s.openPicker);
  const wall = snap.wall;
  const center = snap.view === 'command' ? snap.center : null;

  if (!snap.multiviewAvailable) {
    return (
      <div className={classes.empty}>
        <span className={classes.muted}>{t('remote.wall.unavailable')}</span>
      </div>
    );
  }

  // The tab asks for a wall the computer isn't showing: offer to put it up.
  const showing = wall && (tab === 'command' ? snap.view === 'command' : snap.view === 'multiview');
  if (!showing) {
    return (
      <>
        {tab === 'command' && <CenterChips snap={snap} />}
        <div className={classes.empty}>
          <Icon icon={tab === 'command' ? IconDeviceTv : IconLayoutGrid} size={24} />
          <span className={classes.muted}>{tab === 'command' ? t('remote.command.pick') : t('remote.wall.empty')}</span>
          {tab === 'multiview' && (
            <button type="button" className={classes.wide} data-variant="filled" disabled={snap.player.channelId == null} onClick={() => act({ kind: 'openMultiview' }).catch(fail)}>
              <Icon icon={IconLayoutGrid} size={20} />
              {t('remote.wall.open')}
            </button>
          )}
        </div>
      </>
    );
  }

  const saveLabel = wall.saved && wall.edited ? t('remote.wall.saveChanges') : t('remote.wall.save');
  const canSave = !center || center.id !== 'sports';
  const save = () => {
    if (wall.saved) {
      act({ kind: 'wall', op: { op: 'save', name: null } }).then(() => showToast(t('remote.toast.saved', { name: wall.saved!.name })), fail);
    } else open('name');
  };
  const follows = <SwitchRow key="follows" label={t('multiview.followFocus')} help={t('remote.wall.follows.help')} on={wall.follows} onToggle={() => send({ kind: 'wall', op: { op: 'follows', on: !wall.follows } })} />;

  return (
    <>
      {tab === 'command' && <CenterChips snap={snap} />}
      <div className={classes.wallHead}>
        <span className={classes.wallName}>{center?.name ?? wall.title ?? t('remote.view.multiview')}</span>
        <span className={classes.muted}>{t('remote.picker.budget', { n: wall.budget, total: wall.maxTiles })}</span>
      </div>
      <WallMap wall={wall} />
      <FocusCard wall={wall} />

      <div className={classes.settingsList}>
        {wall.tiles.length > 1 && (
          <div className={classes.settingRow}>
            <span className={classes.listLabel}>{t('remote.wall.layout')}</span>
            <div className={classes.layouts}>
              {LAYOUTS.map((l) => {
                const ok = wall.styles.includes(l.style);
                const on = wall.style === l.style;
                return (
                  <button
                    key={l.style}
                    type="button"
                    className={classes.layoutBtn}
                    data-on={on || undefined}
                    data-off={!ok || undefined}
                    aria-pressed={on}
                    aria-disabled={!ok}
                    aria-label={t(l.full)}
                    onClick={() => (ok ? send({ kind: 'wall', op: { op: 'style', style: l.style } }) : showToast(t(l.needs)))}
                  >
                    <Icon icon={l.icon} size={16} />
                    <span>{t(l.label)}</span>
                  </button>
                );
              })}
            </div>
          </div>
        )}
        {center && <SwitchRow label={t('remote.wall.rail')} help={t('remote.wall.rail.help')} on={center.rail} onToggle={() => send({ kind: 'center', op: { op: 'rail', on: !center.rail } })} />}
        {center && center.ticker != null && (
          <SwitchRow label={t('remote.wall.ticker')} help={t('remote.wall.ticker.help')} on={center.ticker} onToggle={() => send({ kind: 'center', op: { op: 'ticker', on: !center.ticker } })} />
        )}
        {follows}
      </div>

      <div className={classes.row2}>
        <button type="button" className={classes.wide} disabled={wall.tiles.length >= wall.maxTiles} onClick={() => openPicker({ mode: 'add' })}>
          <Icon icon={IconPlus} size={20} />
          {t('multiview.addChannels')}
        </button>
        {canSave && (
          <button type="button" className={classes.wide} disabled={!!wall.saved && !wall.edited} onClick={save}>
            <Icon icon={IconDeviceFloppy} size={20} />
            {saveLabel}
          </button>
        )}
      </div>

      {center && <CenterLists wall={wall} center={center} />}

      <button type="button" className={classes.wide} data-variant="subtle" onClick={() => act({ kind: 'exitWall' }).catch(fail)}>
        <Icon icon={IconArrowBackUp} size={20} />
        {center ? t('remote.wall.exitCenter') : t('remote.wall.exitMultiview')}
      </button>
    </>
  );
}

/** Pick channels for the wall: check to add or take off, or pick one to replace a tile. */
export function PickerSheet({ snap }: { snap: RemoteSnapshot }) {
  const { picker, close } = useSheet();
  const [query, setQuery] = useState('');
  const [tab, setTab] = useState<'fav' | 'all'>('fav');
  const q = query.trim();
  const list = useQuery({
    queryKey: ['remote', 'picker', tab, q],
    queryFn: () => invoke('list_channels', { query: q || null, favouritesOnly: tab === 'fav' && !q, limit: 200 }),
    placeholderData: (prev) => prev,
    staleTime: 60_000,
  });
  const channels = list.data ?? [];
  const nowOf = useNowOf(channels.map((c) => c.id));
  const wall = snap.wall;
  if (!wall) return null;
  const onWall = new Map(wall.tiles.map((x) => [x.channelId, x.slot]));
  const full = wall.tiles.length >= wall.maxTiles;
  const replacing = picker.mode === 'replace' ? wall.tiles.find((x) => x.slot === picker.slot) : null;
  const budget = t('remote.picker.budget', { n: wall.tiles.length, total: wall.maxTiles });

  const pick = (c: Channel) => {
    if (picker.mode === 'replace') {
      close();
      act({ kind: 'wall', op: { op: 'replace', slot: picker.slot, channelId: c.id } }).catch(fail);
      return;
    }
    const slot = onWall.get(c.id);
    act({ kind: 'wall', op: { op: 'toggle', channelId: c.id, on: slot == null } }).catch(fail);
  };

  return (
    <Sheet
      title={replacing ? t('multiview.pickChannel') : t('multiview.addChannels')}
      sub={replacing ? t('multiview.replaceSub', { n: replacing.slot + 1 }) : t('multiview.addSub')}
      tall
      tools={
        <>
          <TextInput classNames={{ input: classes.searchInput }} leftSection={<Icon icon={IconSearch} size={16} />} placeholder={t('multiview.searchChannels')} aria-label={t('multiview.searchChannels')} value={query} onChange={(e) => setQuery(e.currentTarget.value)} />
          {!q && (
            <div className={classes.pills} role="tablist">
              <button type="button" role="tab" aria-selected={tab === 'fav'} className={classes.pill} data-on={tab === 'fav' || undefined} onClick={() => setTab('fav')}>{t('multiview.tab.favourites')}</button>
              <button type="button" role="tab" aria-selected={tab === 'all'} className={classes.pill} data-on={tab === 'all' || undefined} onClick={() => setTab('all')}>{t('multiview.tab.all')}</button>
            </div>
          )}
        </>
      }
      footer={
        picker.mode === 'add' ? (
          <>
            <div className={classes.budget}>
              <div className={classes.dots} aria-hidden>
                {Array.from({ length: wall.maxTiles }, (_, i) => (
                  <span key={i} data-on={i < wall.tiles.length || undefined} />
                ))}
              </div>
              <span className={classes.muted}>{budget}</span>
            </div>
            <button type="button" className={classes.wide} data-variant="filled" onClick={close}>{t('multiview.done')}</button>
          </>
        ) : undefined
      }
    >
      {list.isSuccess && channels.length === 0 && <div className={classes.note}>{t('multiview.noChannels')}</div>}
      {channels.map((c) => {
        const slot = onWall.get(c.id);
        const on = slot != null;
        const locked = slot === 0 && picker.mode === 'add';
        const disabled = picker.mode === 'add' ? locked || (!on && full) : on;
        const p = nowOf(c.id);
        return (
          <button key={c.id} type="button" className={classes.pickRow} data-on={on || undefined} disabled={disabled} onClick={() => pick(c)}>
            <span className={`${classes.mono} ${classes.pickNum}`}>{c.number}</span>
            <span className={classes.pickLogo}>
              <ChannelLogo channelId={c.id} name={c.name} src={c.logo} size={[32, 32]} />
            </span>
            <span className={classes.pickText}>
              <span className={`${classes.pickName} ${classes.ellipsis}`}>{c.name}</span>
              <span className={`${classes.pickSub} ${classes.ellipsis}`}>{p?.title ?? t('channels.noGuide')}</span>
            </span>
            {picker.mode === 'add' && (
              <span className={classes.box} data-on={(on && !locked) || undefined} data-locked={locked || undefined} aria-hidden>
                {on && <Icon icon={IconCheck} size={14} />}
              </span>
            )}
          </button>
        );
      })}
    </Sheet>
  );
}
