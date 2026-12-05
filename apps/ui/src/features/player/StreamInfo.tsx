import { useEffect, useRef, useState } from 'react';
import { Tooltip } from '@mantine/core';
import { IconCheck, IconCopy, IconMovie, IconServer2, IconSparkles, IconVolume, IconWifi, IconX } from '@tabler/icons-react';
import { invoke, listen } from '../../api/ipc';
import type { Channel, PlayerState, SessionStats } from '../../api/types';
import { DLButton } from '../../components/DLButton/DLButton';
import { DLIconButton } from '../../components/DLIconButton/DLIconButton';
import { Icon } from '../../components/Icon/Icon';
import { notifyError } from '../../components/Notify/notify';
import { t } from '../../lib/i18n';
import { copyDiagnostics, prefetchDiagnostics } from '../diagnostics/copyDiagnostics';
import { streamInfoModel, type StreamInfoModel } from './streamInfo';
import classes from './StreamInfo.module.css';

const BUFFER_SLOTS = 30;
/** The health line turns amber while frames dropped within this many samples (1 Hz). */
const DROP_WINDOW = 10;
/** The diagnostics bundle the Copy button puts on the clipboard is refetched this often. */
const DIAG_REFRESH_MS = 5000;

const SECTION_ICON: Record<StreamInfoModel['sections'][number]['key'], typeof IconMovie> = {
  video: IconMovie, rtx: IconSparkles, audio: IconVolume, network: IconWifi, source: IconServer2,
};

/** Live stats (1 Hz) plus the last `BUFFER_SLOTS` buffer samples and recent dropped-frame counts. */
function useSessionStats(): { stats: SessionStats | null; bufferHistory: number[]; recentDrops: number } {
  const [stats, setStats] = useState<SessionStats | null>(null);
  const [bufferHistory, setBufferHistory] = useState<number[]>([]);
  const [drops, setDrops] = useState<number[]>([]);
  useEffect(() => {
    let off: (() => void) | null = null;
    let cancelled = false;
    const onStats = (s: SessionStats) => {
      setStats(s);
      const secs = s.bufferSecs;
      if (secs != null) setBufferHistory((h) => [...h, secs].slice(-BUFFER_SLOTS));
      const dropped = s.droppedFrames;
      if (dropped != null) setDrops((d) => [...d, dropped].slice(-(DROP_WINDOW + 1)));
    };
    void listen('session://stats', onStats).then((u) => (cancelled ? u() : (off = u)));
    void invoke('set_stats_enabled', { enabled: true }).catch(() => undefined);
    return () => {
      cancelled = true;
      off?.();
      void invoke('set_stats_enabled', { enabled: false }).catch(() => undefined);
    };
  }, []);
  // A new session resets the counter; only growth counts.
  const recentDrops = drops.length > 1 ? Math.max(0, (drops.at(-1) ?? 0) - (drops[0] ?? 0)) : 0;
  return { stats, bufferHistory, recentDrops };
}

function BufferGraph({ history }: { history: number[] }) {
  const now = history.at(-1);
  const secs = now != null ? now.toFixed(1) : '–';
  const scale = Math.max(1, ...history);
  const pad = BUFFER_SLOTS - history.length;
  return (
    <div className={`${classes.card} ${classes.buffer}`}>
      <div className={classes.bufferHead}>
        <span>{t('player.info.bufferTitle')}</span>
        <span className={classes.bufferNow}>{t('player.info.bufferSecs', { secs })}</span>
      </div>
      <div className={classes.bufferGraph} role="img" aria-label={t('player.info.bufferGraph', { secs })}>
        {Array.from({ length: pad }, (_, i) => (
          <div key={`pad-${i}`} className={classes.bufferSlot} aria-hidden />
        ))}
        {history.map((v, i) => (
          <div key={i} className={classes.bufferBar} style={{ height: `${Math.max(6, (v / scale) * 100)}%` }} aria-hidden />
        ))}
      </div>
    </div>
  );
}

function CopyButton() {
  const [copied, setCopied] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => () => {
    if (timer.current) clearTimeout(timer.current);
  }, []);
  // Ready before the click (see copyDiagnostics), and kept fresh while the panel is open.
  useEffect(() => {
    void prefetchDiagnostics().catch(() => undefined);
    const id = setInterval(() => void prefetchDiagnostics().catch(() => undefined), DIAG_REFRESH_MS);
    return () => clearInterval(id);
  }, []);
  const copy = async () => {
    const err = await copyDiagnostics();
    if (err) {
      notifyError(err);
      return;
    }
    setCopied(true);
    if (timer.current) clearTimeout(timer.current);
    timer.current = setTimeout(() => setCopied(false), 1500);
  };
  return (
    <Tooltip label={t('player.info.copyHelp')} withinPortal>
      <DLButton variant="subtle" size="xs" className={classes.copy} icon={copied ? IconCheck : IconCopy} onClick={() => void copy()}>
        {copied ? t('player.info.copied') : t('player.info.copy')}
      </DLButton>
    </Tooltip>
  );
}

export interface StreamInfoProps {
  player: PlayerState;
  sourceName: string;
  channel: Channel | undefined;
  onClose: () => void;
}

/** Stream info: health line, four headline numbers, buffer graph, then Video / RTX Video / Audio / Network / Source. */
export function StreamInfo({ player, sourceName, channel, onClose }: StreamInfoProps) {
  const { stats, bufferHistory, recentDrops } = useSessionStats();
  const m = streamInfoModel({ stats, player, sourceName, channel, recentDrops });
  return (
    <aside className={classes.panel} aria-label={t('player.info.title')}>
      <div className={classes.head}>
        <span className={classes.title}>{t('player.info.title')}</span>
        <CopyButton />
        <DLIconButton label={t('player.info.closeHelp')} icon={IconX} size="xs" onClick={onClose} />
      </div>
      <div className={classes.health} data-tone={m.health.tone} role="status">
        <span className={classes.healthDot} aria-hidden />
        <span className={classes.healthLabel}>{m.health.label}</span>
        {m.health.detail && <span className={classes.healthDetail}>{m.health.detail}</span>}
      </div>
      <div className={classes.body}>
        <div className={classes.hero}>
          {m.hero.map((h) => (
            <div key={h.label} className={`${classes.card} ${classes.stat}`}>
              <span className={classes.statLabel}>{h.label}</span>
              <span className={classes.statValue}>
                {h.value}
                {h.unit && <span className={classes.statUnit}>{h.unit}</span>}
              </span>
              <span className={classes.statSub}>{h.sub ?? ' '}</span>
            </div>
          ))}
        </div>
        <BufferGraph history={bufferHistory} />
        {m.sections.map((s) => (
          <section key={s.key} className={classes.section} aria-label={s.title}>
            <div className={classes.sectionTitle}>
              <Icon icon={SECTION_ICON[s.key]} size={14} />
              {s.title}
            </div>
            {s.rows.map(([k, v]) => (
              <div key={k} className={classes.row}>
                <span className={classes.rowKey}>{k}</span>
                <span className={classes.rowValue}>{v}</span>
              </div>
            ))}
          </section>
        ))}
        {m.footer && <div className={classes.footer}>{m.footer}</div>}
      </div>
    </aside>
  );
}
