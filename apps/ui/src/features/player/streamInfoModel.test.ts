import { describe, expect, it } from 'vitest';
import type { PlayerState, SessionStats } from '../../api/types';
import { displayLabel, rtxInUse, streamInfoModel } from './streamInfoModel';

const stats = {
  resolution: '1920x1080', videoCodec: 'h264', audioCodec: 'aac', bitrateKbps: 8400, droppedFrames: 0, bufferSecs: 10, deinterlace: 'no',
  hwdecCurrent: 'd3d11va', sourceIndex: 1, sourceCount: 3, fps: 59.94, hdr: false, transfer: 'bt.1886', toneMapped: null, primaries: 'bt.709',
  bitDepth: 8, audioChannels: 'stereo', audioSampleRate: 48000, downloadKbps: 11200, avsyncMs: 3, container: 'mpegts',
  rtxUpscale: null, rtxHdrRequested: false, rtxHdrActive: null, rtxHdrSdrDisplay: false,
  outputResolution: '1920x1080', displayTransfer: 'bt.1886', displayPeakNits: null, videoProfile: 'High', audioProfile: 'LC',
  sessionTag: '7f3ac21e', sessionSecs: 872,
} as SessionStats;
const player = { state: 'Playing', width: 1920, height: 1080, videoCodec: 'h264', hwdecCurrent: 'd3d11va' } as PlayerState;
const model = (s: Partial<SessionStats> = {}, p: Partial<PlayerState> = {}, recentDrops = 0) =>
  streamInfoModel({ stats: { ...stats, ...s }, player: { ...player, ...p }, sourceName: 'Demo server', channel: { number: 9, name: 'Tidepool Nature' }, recentDrops });
const section = (m: ReturnType<typeof model>, key: string) => m.sections.find((s) => s.key === key);

describe('streamInfoModel', () => {
  it('builds the headline numbers and rows', () => {
    const m = model();
    expect(m.hero.map((h) => [h.value, h.unit, h.sub])).toEqual([
      ['1080p', null, '59.94 fps'],
      ['8.4', 'Mb/s', '11.2 Mb/s download'],
      ['H.264', null, 'SDR'],
      ['AAC', null, 'Stereo · 48 kHz'],
    ]);
    expect(section(m, 'video')?.rows).toEqual([
      ['Resolution', '1920 × 1080'], ['Frame rate', '59.94 fps'], ['Codec', 'H.264 High'], ['HDR', 'No'],
      ['Color', 'BT.709 · 8-bit'], ['Deinterlace', 'Off'], ['Decoder', 'd3d11va (hardware)'],
    ]);
    expect(section(m, 'audio')?.rows[0]).toEqual(['Codec', 'AAC-LC']);
    expect(section(m, 'network')?.rows).toEqual([['Bitrate', '8.4 Mb/s'], ['Download', '11.2 Mb/s'], ['Dropped frames', '0'], ['Container', 'MPEG-TS']]);
    expect(section(m, 'source')?.rows).toEqual([['Server', 'Demo server'], ['Channel', '9 Tidepool Nature'], ['Stream', '1 of 3'], ['State', 'Playing']]);
    expect(m.footer).toBe('Session 7f3a·c21e · up 00:14:32');
  });

  it('keeps only the codec name from mpv\'s long description', () => {
    const m = model({ videoCodec: 'H.264 / AVC / MPEG-4 AVC / MPEG-4 part 10' }, { videoCodec: null });
    expect(m.hero[2]?.value).toBe('H.264');
    expect(section(m, 'video')?.rows[2]).toEqual(['Codec', 'H.264 High']);
    expect(model({ videoCodec: null }, { videoCodec: 'HEVC / H.265 / High Efficiency Video Coding' }).hero[2]?.value).toBe('HEVC');
    expect(model({ audioCodec: 'E-AC-3 / Dolby Digital Plus' }).hero[3]?.value).toBe('E-AC-3');
  });

  it('says how playback is going', () => {
    expect(model().health).toEqual({ tone: 'ok', label: 'Playing smoothly', detail: '0 dropped · A/V +3 ms' });
    expect(model({ droppedFrames: 12 }, {}, 4).health.tone).toBe('warn');
    expect(model({}, { state: 'Buffering' }).health.label).toBe('Buffering');
    expect(model({}, { state: 'Failed' }).health.tone).toBe('failed');
    expect(model({}, { state: 'Paused' }).health.tone).toBe('idle');
  });

  it('hides the RTX Video section unless an RTX feature is on', () => {
    expect(section(model(), 'rtx')).toBeUndefined();
    expect(rtxInUse(null)).toBe(false);
  });

  it('shows only the Super Resolution rows when only Super Resolution is on', () => {
    const m = model({ rtxUpscale: 2, outputResolution: '3840x2160' });
    expect(section(m, 'rtx')?.rows).toEqual([['Super Resolution', '2× requested'], ['Output', '3840 × 2160']]);
    expect(m.hero[0]?.sub).toBe('59.94 fps · upscaled 2×');
  });

  it('shows only the RTX HDR rows when only RTX HDR is on', () => {
    const m = model({ rtxHdrRequested: true, rtxHdrActive: true, displayTransfer: 'pq', displayPeakNits: 1000 });
    expect(section(m, 'rtx')?.rows).toEqual([['RTX HDR', 'On'], ['Display', 'HDR10 · 1000 nits']]);
    expect(m.hero[2]?.sub).toBe('RTX HDR on');
    expect(section(model({ rtxHdrRequested: true, hdr: true }), 'rtx')?.rows[0]).toEqual(['RTX HDR', 'Skipped (HDR source)']);
    expect(section(model({ rtxHdrSdrDisplay: true }), 'rtx')?.rows[0]).toEqual(['RTX HDR', 'Off (SDR display)']);
    expect(section(model({ rtxHdrSdrDisplay: true, hdr: true }), 'rtx')).toBeUndefined();
  });

  it('labels the display', () => {
    expect(displayLabel({ ...stats, displayTransfer: 'pq', displayPeakNits: 1000 })).toBe('HDR10 · 1000 nits');
    expect(displayLabel({ ...stats, displayTransfer: 'bt.1886', displayPeakNits: 203 })).toBe('SDR');
    expect(displayLabel({ ...stats, displayTransfer: null })).toBeNull();
  });
});
