import { useEffect, useRef, useState } from 'react';
import { TextInput } from '@mantine/core';
import { useQuery } from '@tanstack/react-query';
import { IconMovie, IconServer2, IconSparkles, IconVolume, IconWifi } from '@tabler/icons-react';
import { invoke } from '../api/ipc';
import { useChannel, useSources } from '../api/queries';
import type { Channel } from '../api/types';
import { Icon } from '../components/Icon/Icon';
import { t } from '../lib/i18n';
import { appendDigit, NUMBER_ENTRY_TIMEOUT_MS } from '../lib/numberEntry';
import { streamDetails, trackLabel } from '../features/player/PlayerMenus';
import { streamInfoModel, type StreamInfoModel } from '../features/player/streamInfoModel';
import { act, send, showToast } from './connection';
import type { RemoteSnapshot } from './protocol';
import { Keypad, PickRow, Sheet, SwitchRow, useSheet } from './ui';
import classes from './Remote.module.css';

export function AudioSheet({ snap }: { snap: RemoteSnapshot }) {
  const close = useSheet((s) => s.close);
  const tracks = snap.player.tracks.filter((x) => x.kind === 'audio');
  return (
    <Sheet title={t('remote.sheet.audio')}>
      {tracks.map((x) => (
        <PickRow
          key={x.id}
          label={trackLabel(x)}
          selected={x.selected}
          onPick={() => {
            send({ kind: 'setAudioTrack', id: x.id });
            close();
          }}
        />
      ))}
    </Sheet>
  );
}

export function SubtitleSheet({ snap }: { snap: RemoteSnapshot }) {
  const close = useSheet((s) => s.close);
  const tracks = snap.player.tracks.filter((x) => x.kind === 'sub');
  const none = !tracks.some((x) => x.selected);
  const pick = (id: number | null) => {
    send({ kind: 'setSubtitleTrack', id });
    close();
  };
  return (
    <Sheet title={t('remote.sheet.subs')}>
      <PickRow label={t('player.subtitlesOff')} selected={none} onPick={() => pick(null)} />
      {tracks.map((x) => (
        <PickRow key={x.id} label={trackLabel(x)} selected={x.selected} onPick={() => pick(x.id)} />
      ))}
    </Sheet>
  );
}

export function StreamSheet({ snap }: { snap: RemoteSnapshot }) {
  const close = useSheet((s) => s.close);
  const channelId = snap.player.channelId;
  const list = useQuery({
    queryKey: ['player', 'streams', channelId],
    queryFn: () => invoke('get_channel_streams', { channelId: channelId! }),
    enabled: channelId != null,
    staleTime: 0,
  });
  const current = list.data?.sourceIndex != null ? list.data.sourceIndex - 1 : null;
  return (
    <Sheet title={t('remote.sheet.stream')}>
      {list.isError && <div className={classes.note}>{(list.error as { message?: string }).message}</div>}
      {list.data?.streams.map((s) => (
        <PickRow
          key={s.streamId}
          label={s.name}
          extra={s.provider}
          meta={streamDetails(s)}
          selected={s.index === current}
          onPick={() => {
            close();
            if (s.index === current) return;
            act({ kind: 'switchStream', index: s.index }).then(
              () => {
                showToast(t('remote.toast.streamSwitched', { n: s.index + 1 }));
                void list.refetch();
              },
              (e: { message: string }) => showToast(e.message),
            );
          }}
        />
      ))}
      <div className={classes.note}>{t('player.streamsNote')}</div>
    </Sheet>
  );
}

const SECTION_ICON: Record<StreamInfoModel['sections'][number]['key'], typeof IconMovie> = {
  video: IconMovie, rtx: IconSparkles, audio: IconVolume, network: IconWifi, source: IconServer2,
};
const BUFFER_SLOTS = 30;

/** Stream info, as the on-screen panel shows it, from the stats Downlink sends while this is open. */
export function InfoSheet({ snap }: { snap: RemoteSnapshot }) {
  const { data: channel } = useChannel(snap.player.channelId);
  const sources = useSources();
  // Stats flow only while a phone has this sheet open.
  useEffect(() => {
    send({ kind: 'wantStats', on: true });
    return () => send({ kind: 'wantStats', on: false });
  }, []);
  const sourceName = snap.surface?.sourceName ?? sources.data?.find((s) => s.id === channel?.sourceId)?.name ?? '–';
  const m = streamInfoModel({ stats: snap.stats, player: snap.player, sourceName, channel, recentDrops: snap.recentDrops });
  const history = snap.bufferHistory;
  const scale = Math.max(1, ...history);
  const nowSecs = history.at(-1);
  const onScreen = snap.surface?.infoOpen ?? false;
  return (
    <Sheet title={t('remote.sheet.info')}>
      {snap.surface && (
        <SwitchRow label={t('remote.info.onScreen')} help={t('remote.info.onScreen.help')} on={onScreen} onToggle={() => send({ kind: 'setInfo', open: !onScreen })} />
      )}
      <div className={classes.health} data-tone={m.health.tone} role="status">
        <span className={classes.healthDot} aria-hidden />
        <span>{m.health.label}</span>
        {m.health.detail && <span className={classes.healthDetail}>{m.health.detail}</span>}
      </div>
      <div className={classes.statGrid}>
        {m.hero.map((h) => (
          <div key={h.label} className={classes.stat}>
            <span className={classes.muted}>{h.label}</span>
            <span className={classes.statValue}>
              {h.value}
              {h.unit && <span className={classes.statUnit}>{h.unit}</span>}
            </span>
            <span className={`${classes.label} ${classes.ellipsis}`} style={{ textTransform: 'none', letterSpacing: 0, fontWeight: 500 }}>{h.sub ?? ' '}</span>
          </div>
        ))}
      </div>
      <div className={classes.bufferCard}>
        <div className={classes.bufferHead}>
          <span>{t('player.info.bufferTitle')}</span>
          <span>{t('player.info.bufferSecs', { secs: nowSecs != null ? nowSecs.toFixed(1) : '–' })}</span>
        </div>
        <div className={classes.bufferBars} role="img" aria-label={t('player.info.bufferGraph', { secs: nowSecs != null ? nowSecs.toFixed(1) : '–' })}>
          {Array.from({ length: BUFFER_SLOTS - history.length }, (_, i) => (
            <span key={`pad-${i}`} style={{ height: '6%', opacity: 0.3 }} />
          ))}
          {history.map((v, i) => (
            <span key={i} style={{ height: `${Math.max(6, (v / scale) * 100)}%` }} />
          ))}
        </div>
      </div>
      {m.sections.map((sec) => (
        <section key={sec.key} className={classes.infoSection} aria-label={sec.title}>
          <div className={`${classes.label} ${classes.infoSectionTitle}`}>
            <Icon icon={SECTION_ICON[sec.key]} size={14} />
            {sec.title}
          </div>
          {sec.rows.map(([k, v]) => (
            <div key={k} className={classes.kv}>
              <span>{k}</span>
              <span>{v}</span>
            </div>
          ))}
        </section>
      ))}
      {m.footer && <div className={classes.footer}>{m.footer}</div>}
    </Sheet>
  );
}

/** Type a channel number; it tunes after a pause, or at once with Enter (as on the keyboard). */
export function KeypadSheet() {
  const close = useSheet((s) => s.close);
  const [digits, setDigits] = useState('');
  const [match, setMatch] = useState<{ state: 'idle' | 'match' | 'miss'; channel?: Channel }>({ state: 'idle' });
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const lookup = useRef(0);
  // The pause timer fires with an older render's closure: read the latest match from a ref.
  const matchRef = useRef(match);
  useEffect(() => {
    matchRef.current = match;
  }, [match]);

  // Show which channel the digits name while typing (catalog only; nothing plays until Enter or the pause).
  useEffect(() => {
    if (!digits) return;
    const req = ++lookup.current;
    void invoke('find_channel_number', { number: Number(digits) })
      .then(async (id) => {
        if (req !== lookup.current) return;
        if (id == null) setMatch({ state: 'miss' });
        else setMatch({ state: 'match', channel: await invoke('get_channel', { channelId: id }) });
      })
      .catch(() => undefined);
  }, [digits]);
  useEffect(() => () => {
    if (timer.current) clearTimeout(timer.current);
  }, []);

  const tune = (value: string) => {
    if (timer.current) clearTimeout(timer.current);
    if (!value) return;
    act({ kind: 'tuneNumber', number: Number(value) }).then(
      () => {
        const ch = matchRef.current.channel;
        if (ch) showToast(t('remote.toast.tuned', { number: ch.number ?? value, name: ch.name }));
        close();
      },
      (e: { message: string }) => {
        setMatch({ state: 'miss' });
        showToast(e.message);
      },
    );
  };
  const add = (d: string) => {
    const next = appendDigit(digits, d);
    setDigits(next);
    if (timer.current) clearTimeout(timer.current);
    timer.current = setTimeout(() => tune(next), NUMBER_ENTRY_TIMEOUT_MS + 800);
  };
  const del = () => {
    if (timer.current) clearTimeout(timer.current);
    const next = digits.slice(0, -1);
    setDigits(next);
    if (!next) setMatch({ state: 'idle' });
  };
  const hint =
    !digits ? t('remote.keypad.hint')
      : match.state === 'miss' ? t('player.noSuchChannel', { number: digits })
        : match.channel ? t('remote.keypad.match', { number: match.channel.number ?? digits, name: match.channel.name })
          : ' ';
  return (
    <Sheet title={t('remote.channelNumber')}>
      <div className={classes.entry}>
        <div className={classes.entryBox}>
          <span>{digits}</span>
          <span className={classes.caret} aria-hidden />
        </div>
        <div className={classes.entryHint} data-miss={(digits && match.state === 'miss') || undefined} data-match={(digits && match.state === 'match') || undefined} aria-live="polite">
          {hint}
        </div>
      </div>
      <div style={{ padding: '0 0.5rem' }}>
        <Keypad onDigit={add} onDelete={del} onEnter={() => tune(digits)} canEnter={digits.length > 0} />
      </div>
    </Sheet>
  );
}

/** Name a new command center (saving the wall from the phone). */
export function NameSheet({ snap }: { snap: RemoteSnapshot }) {
  const close = useSheet((s) => s.close);
  const [name, setName] = useState(snap.wall?.saved?.name ?? t('command.name.default'));
  const save = () => {
    const n = name.trim();
    if (!n) return;
    act({ kind: 'wall', op: { op: 'save', name: n } }).then(
      () => {
        showToast(t('remote.toast.saved', { name: n }));
        close();
      },
      (e: { message: string }) => showToast(e.message),
    );
  };
  return (
    <Sheet title={t('remote.wall.saveName')}>
      <form
        className={classes.nameForm}
        onSubmit={(e) => {
          e.preventDefault();
          save();
        }}
      >
        <TextInput aria-label={t('remote.wall.saveName')} value={name} maxLength={80} onChange={(e) => setName(e.currentTarget.value)} data-autofocus />
        <button type="submit" className={classes.wide} data-variant="filled" disabled={!name.trim()}>
          {t('remote.wall.save')}
        </button>
      </form>
    </Sheet>
  );
}
