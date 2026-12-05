// Stream info panel model (DESIGN.md §8, player): a health line, four headline numbers, then Video /
// RTX Video / Audio / Network / Source rows. Pure so the formatting is testable; the panel renders it.

import type { PlayerState, SessionStats } from '../../api/types';
import { t } from '../../lib/i18n';
import { formatUptime } from '../../lib/time';
import { streamPosition } from './PlayerMenus';

const DASH = '–';

const VIDEO_CODECS: Record<string, string> = { h264: 'H.264', avc: 'H.264', hevc: 'HEVC', h265: 'HEVC', mpeg2video: 'MPEG-2', av1: 'AV1', vp9: 'VP9' };
const AUDIO_CODECS: Record<string, string> = {
  ac3: 'AC-3', eac3: 'E-AC-3', aac: 'AAC', aac_latm: 'AAC', mp2: 'MP2', mp3: 'MP3', dts: 'DTS', truehd: 'TrueHD', opus: 'Opus', flac: 'FLAC', vorbis: 'Vorbis',
};
const CONTAINERS: Record<string, string> = { mpegts: 'MPEG-TS', hls: 'HLS', mov: 'MP4', 'mov,mp4,m4a,3gp,3g2,mj2': 'MP4', matroska: 'Matroska', 'matroska,webm': 'Matroska' };

/** A codec name as mpv reports it: a short name ("h264") or ffmpeg's long description
 *  ("H.264 / AVC / MPEG-4 AVC / MPEG-4 part 10"), of which only the first part is kept. */
const codecKey = (c: string) => c.split(' / ')[0]?.trim() || c;
const videoCodec = (c: string | null | undefined) => {
  if (!c) return null;
  const k = codecKey(c);
  return VIDEO_CODECS[k.toLowerCase()] ?? (k === c ? k.toUpperCase() : k);
};
const audioCodec = (c: string | null | undefined) => {
  if (!c) return null;
  const k = codecKey(c);
  return AUDIO_CODECS[k.toLowerCase()] ?? (k === c ? k.replace(/_/g, ' ').toUpperCase() : k);
};
const upper = (v: string | null | undefined) => v?.toUpperCase() ?? null;
const join = (parts: (string | null | undefined)[]) => parts.filter(Boolean).join(' · ') || DASH;
/** Trim to at most two decimals without trailing zeros: 30 → "30", 29.97 → "29.97", 2 → "2". */
const trim = (n: number) => String(Number(n.toFixed(2)));
const mbps = (kbps: number | null | undefined) => (kbps != null ? (kbps / 1000).toFixed(1) : null);
const capital = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
/** "1920x1080" → [1920, 1080]. */
const size = (r: string | null | undefined) => {
  const m = r?.match(/^\s*(\d+)\s*x\s*(\d+)\s*$/i);
  return m ? [Number(m[1]), Number(m[2])] as const : null;
};

export type Health = 'ok' | 'warn' | 'failed' | 'idle';

export interface StreamInfoModel {
  health: { tone: Health; label: string; detail: string | null };
  hero: { label: string; value: string; unit: string | null; sub: string | null }[];
  sections: { key: 'video' | 'rtx' | 'audio' | 'network' | 'source'; title: string; rows: [string, string][] }[];
  /** "Session 7f3a·c21e · up 00:14:32"; null before a session started. */
  footer: string | null;
}

/** RTX Super Resolution or RTX HDR is turned on for this video (or held off on an SDR display). */
export function rtxInUse(stats: SessionStats | null | undefined): boolean {
  return !!stats && (stats.rtxUpscale != null || !!stats.rtxHdrRequested || (!!stats.rtxHdrSdrDisplay && stats.hdr !== true));
}

function rtxHdrState(stats: SessionStats): string | null {
  if (stats.rtxHdrRequested) {
    return stats.hdr === true ? t('player.info.rtxHdr.skipped')
      : stats.rtxHdrActive === true ? t('player.info.rtxHdr.on')
      : stats.rtxHdrActive === false ? t('player.info.rtxHdr.off')
      : t('player.info.rtxHdr.pending');
  }
  return stats.rtxHdrSdrDisplay && stats.hdr !== true ? t('player.info.rtxHdr.sdrDisplay') : null;
}

/** The Video card's subtitle while RTX HDR is requested: "RTX HDR on". */
function rtxHdrShort(stats: SessionStats): string {
  return stats.hdr === true ? t('player.info.rtxHdrShort.skipped')
    : stats.rtxHdrActive === true ? t('player.info.rtxHdrShort.on')
    : stats.rtxHdrActive === false ? t('player.info.rtxHdrShort.off')
    : t('player.info.rtxHdrShort.pending');
}

/** "HDR10 · 1000 nits", "SDR"; null when mpv has not reported a target yet. */
export function displayLabel(stats: SessionStats): string | null {
  const trc = stats.displayTransfer?.toLowerCase();
  if (!trc) return null;
  const kind = trc === 'pq' ? 'HDR10' : trc === 'hlg' ? 'HLG' : t('player.info.sdr');
  const nits = trc === 'pq' || trc === 'hlg' ? stats.displayPeakNits : null;
  return nits != null ? `${kind} · ${t('player.info.nits', { n: Math.round(nits) })}` : kind;
}

/** "7f3ac21e" → "7f3a·c21e". */
const tag = (s: string) => (s.length === 8 ? `${s.slice(0, 4)}·${s.slice(4)}` : s);

/**
 * @param recentDrops frames dropped over the last few samples (the health line turns amber when > 0).
 */
export function streamInfoModel(input: {
  stats: SessionStats | null;
  player: PlayerState;
  sourceName: string;
  channel: { number: number | string | null; name: string } | undefined;
  recentDrops: number;
}): StreamInfoModel {
  const { stats, player, sourceName, channel, recentDrops } = input;
  const dims = size(stats?.resolution) ?? (player.width && player.height ? [player.width, player.height] as const : null);
  const fps = stats?.fps != null ? t('player.info.fps', { n: trim(stats.fps) }) : null;
  const vCodec = videoCodec(stats?.videoCodec ?? player.videoCodec);
  const aCodec = audioCodec(stats?.audioCodec);
  const channels = stats?.audioChannels ? capital(stats.audioChannels) : null;
  const rate = stats?.audioSampleRate ? t('player.info.khz', { n: trim(stats.audioSampleRate / 1000) }) : null;
  const avsync = stats?.avsyncMs != null ? `${Math.round(stats.avsyncMs) > 0 ? '+' : ''}${Math.round(stats.avsyncMs)} ms` : null;
  const dropped = stats?.droppedFrames ?? null;
  const transfer = upper(stats?.transfer) ?? DASH;
  const upscale = stats?.rtxUpscale != null ? trim(stats.rtxUpscale) : null;
  const rtxHdr = stats ? rtxHdrState(stats) : null;

  const hdr =
    stats?.hdr == null ? DASH
    : stats.rtxHdrActive ? t(stats.toneMapped ? 'player.info.hdrRtxToneMapped' : 'player.info.hdrRtx', { transfer })
    : !stats.hdr ? t('player.info.hdrNo')
    : t(stats.toneMapped ? 'player.info.hdrToneMapped' : 'player.info.hdrYes', { transfer });

  const state = player.state;
  const health: StreamInfoModel['health'] =
    state === 'Failed' ? { tone: 'failed', label: t('player.state.Failed'), detail: null }
    : state === 'Resolving' || state === 'Connecting' || state === 'Buffering'
      ? { tone: 'warn', label: t('player.info.health.buffering'), detail: null }
    : state === 'Paused' ? { tone: 'idle', label: t('player.info.health.paused'), detail: null }
    : state !== 'Playing' ? { tone: 'idle', label: t('player.info.health.stopped'), detail: null }
    : {
        tone: recentDrops > 0 ? 'warn' : 'ok',
        label: t(recentDrops > 0 ? 'player.info.health.dropping' : 'player.info.health.smooth'),
        detail: [dropped != null ? t('player.info.droppedCount', { n: dropped }) : null, avsync ? t('player.info.avsyncShort', { v: avsync }) : null]
          .filter(Boolean).join(' · ') || null,
      };

  const hero: StreamInfoModel['hero'] = [
    {
      label: t('player.info.picture'),
      value: dims ? `${dims[1]}p` : DASH,
      unit: null,
      sub: [fps, upscale ? t('player.info.upscaled', { n: upscale }) : null].filter(Boolean).join(' · ') || null,
    },
    {
      label: t('player.info.bitrate'),
      value: mbps(stats?.bitrateKbps) ?? DASH,
      unit: stats?.bitrateKbps != null ? t('player.info.mbpsUnit') : null,
      sub: stats?.downloadKbps != null ? t('player.info.downloadSub', { n: mbps(stats.downloadKbps) as string }) : null,
    },
    {
      label: t('player.info.video'),
      value: vCodec ?? DASH,
      unit: null,
      sub: stats?.rtxHdrRequested ? rtxHdrShort(stats) : stats?.hdr == null ? null : stats.hdr ? t('player.info.hdrSub', { transfer }) : t('player.info.sdr'),
    },
    {
      label: t('player.info.audio'),
      value: aCodec ?? DASH,
      unit: null,
      sub: [channels, rate].filter(Boolean).join(' · ') || null,
    },
  ];

  const sections: StreamInfoModel['sections'] = [
    {
      key: 'video',
      title: t('player.info.video'),
      rows: [
        [t('player.info.resolution'), dims ? `${dims[0]} × ${dims[1]}` : DASH],
        [t('player.info.frameRate'), fps ?? DASH],
        [t('player.info.codec'), [vCodec, stats?.videoProfile].filter(Boolean).join(' ') || DASH],
        [t('player.info.hdr'), hdr],
        [t('player.info.color'), join([upper(stats?.primaries), stats?.bitDepth != null ? t('player.info.bitDepth', { n: stats.bitDepth }) : null])],
        [t('player.info.deinterlace'), deinterlaceLabel(stats?.deinterlace)],
        [t('player.info.decoder'), decoderLabel(stats?.hwdecCurrent ?? player.hwdecCurrent)],
      ],
    },
  ];
  if (stats && rtxInUse(stats)) {
    const out = size(stats.outputResolution);
    const rows: [string, string][] = [];
    if (upscale) {
      rows.push([t('player.info.superResolution'), t('player.info.upscaleRequested', { n: upscale })]);
      rows.push([t('player.info.output'), out ? `${out[0]} × ${out[1]}` : DASH]);
    }
    if (rtxHdr) {
      rows.push([t('player.info.rtxHdr'), rtxHdr]);
      rows.push([t('player.info.display'), displayLabel(stats) ?? DASH]);
    }
    sections.push({ key: 'rtx', title: t('player.info.rtx'), rows });
  }
  sections.push(
    {
      key: 'audio',
      title: t('player.info.audio'),
      rows: [
        [t('player.info.codec'), aCodec ? (stats?.audioProfile ? `${aCodec}-${stats.audioProfile}` : aCodec) : DASH],
        [t('player.info.channels'), channels ?? DASH],
        [t('player.info.sampleRate'), rate ?? DASH],
        [t('player.info.avsync'), avsync ?? DASH],
      ],
    },
    {
      key: 'network',
      title: t('player.info.network'),
      rows: [
        [t('player.info.bitrate'), stats?.bitrateKbps != null ? `${mbps(stats.bitrateKbps)} ${t('player.info.mbpsUnit')}` : DASH],
        [t('player.info.download'), stats?.downloadKbps != null ? `${mbps(stats.downloadKbps)} ${t('player.info.mbpsUnit')}` : DASH],
        [t('player.info.dropped'), dropped != null ? String(dropped) : DASH],
        [t('player.info.container'), stats?.container ? (CONTAINERS[stats.container.toLowerCase()] ?? stats.container.toUpperCase()) : DASH],
      ],
    },
    {
      key: 'source',
      title: t('player.info.source'),
      rows: [
        [t('player.info.server'), sourceName || DASH],
        [t('player.info.channel'), channel ? `${channel.number ?? ''} ${channel.name}`.trim() : DASH],
        ...(streamPosition(stats) ? [[t('player.info.stream'), streamPosition(stats) as string] as [string, string]] : []),
        [t('player.info.state'), stateLabel(player.state)],
      ],
    },
  );

  const footer = stats?.sessionTag
    ? t('player.info.sessionLine', { id: tag(stats.sessionTag), up: formatUptime(stats.sessionSecs ?? 0) })
    : null;
  return { health, hero, sections, footer };
}

/** mpv `deinterlace`: "no" / "yes" / "auto" (older builds may report a filter name). */
function deinterlaceLabel(v: string | null | undefined): string {
  if (!v) return DASH;
  const k = v.toLowerCase();
  return k === 'no' ? t('player.info.off') : k === 'yes' ? t('player.info.on') : k === 'auto' ? t('player.info.auto') : v;
}

/** mpv `hwdec-current`: "no" = software, else "d3d11va (hardware)". */
function decoderLabel(v: string | null | undefined): string {
  if (!v) return DASH;
  return v === 'no' ? t('player.info.software') : t('player.info.hardware', { name: v });
}

function stateLabel(s: PlayerState['state']): string {
  switch (s) {
    case 'Playing': return t('player.info.health.playing');
    case 'Paused': return t('player.info.health.paused');
    case 'Failed': return t('player.state.Failed');
    case 'Resolving':
    case 'Connecting':
    case 'Buffering': return t('player.info.health.buffering');
    default: return t('player.info.health.stopped');
  }
}
