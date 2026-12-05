import { useEffect, useState, type ReactNode } from 'react';
import type { Meta, StoryObj } from '@storybook/react-vite';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { idleState, mockTracks } from '../api/ipc.mock';
import type { PlayerState } from '../api/types';
import { nowEpoch } from '../lib/time';
import { useRemote, type LinkStatus } from './connection';
import type { RemoteSnapshot } from './protocol';
import { RemoteApp } from './RemoteApp';
import { useSheet, type SheetKind } from './ui';

const now = nowEpoch();

const live: PlayerState = {
  ...idleState(),
  state: 'Playing',
  mode: 'live',
  channelId: 100,
  seekable: true,
  volume: 70,
  tracks: mockTracks(),
  videoCodec: 'h264',
  width: 1920,
  height: 1080,
  timeline: { playheadUtc: now - 95, liveEdgeUtc: now, bufferStartUtc: now - 1800, archiveStartUtc: null, behindLiveSecs: 95, source: 'buffer' },
};

const base: RemoteSnapshot = {
  route: '/player',
  view: 'player',
  zone: 'UTC',
  player: live,
  fullscreen: false,
  mini: false,
  multiviewAvailable: true,
  surface: { infoOpen: false, canRestart: true, canSkip: true, showGoLive: true, behindLive: 95, canSwitchStream: true, sourceName: 'Home server', pendingUtc: null },
  wall: null,
  center: null,
  stats: null,
  bufferHistory: [4, 5, 6, 6, 7, 7, 8, 8, 8, 9, 9, 9],
  recentDrops: 0,
};

const wall: RemoteSnapshot = {
  ...base,
  route: '/multiview',
  view: 'multiview',
  surface: null,
  wall: {
    tiles: [100, 101, 102, 103].map((id, slot) => ({ slot, channelId: id, state: 'Playing', failure: null })),
    order: [0, 1, 2, 3],
    focused: 1,
    audible: 0,
    style: 'grid',
    styles: ['featured', 'grid'],
    follows: false,
    budget: 4,
    maxTiles: 6,
    title: null,
    edited: false,
    saved: null,
  },
};

const center: RemoteSnapshot = {
  ...wall,
  route: '/multiview/c/1',
  view: 'command',
  wall: { ...wall.wall!, saved: { id: 1, name: 'Morning news' }, edited: true, style: 'featured' },
  center: { id: 1, name: 'Morning news', rail: true, ticker: false, overflow: [104, 105], canAdd: true },
};

function Phone({ status = 'connected', snapshot, sheet, children }: { status?: LinkStatus; snapshot: RemoteSnapshot | null; sheet?: SheetKind; children: ReactNode }) {
  const [client] = useState(() => new QueryClient());
  useEffect(() => {
    useRemote.setState({ status, hostName: 'Living room PC', snapshot, toast: null });
    useSheet.setState({ sheet: sheet ?? null, picker: { mode: 'add' } });
  }, [status, snapshot, sheet]);
  return (
    <QueryClientProvider client={client}>
      <div style={{ width: 390, height: 844, position: 'relative', overflow: 'hidden', borderRadius: 24, boxShadow: '0 0 0 1px var(--dl-hairline-strong)' }}>{children}</div>
    </QueryClientProvider>
  );
}

const meta: Meta<typeof Phone> = {
  title: 'Remote/Phone',
  component: Phone,
  render: (args) => (
    <Phone {...args}>
      <RemoteApp />
    </Phone>
  ),
};
export default meta;
type Story = StoryObj<typeof Phone>;

export const Pairing: Story = { args: { status: 'unpaired', snapshot: null } };
export const LivePlaying: Story = { args: { snapshot: base } };
export const Paused: Story = { args: { snapshot: { ...base, player: { ...live, state: 'Paused' } } } };
export const AtLiveEdge: Story = {
  args: { snapshot: { ...base, surface: { ...base.surface!, showGoLive: false, behindLive: 0 }, player: { ...live, timeline: { ...live.timeline!, playheadUtc: now, behindLiveSecs: 0 } } } },
};
export const Movie: Story = {
  args: { snapshot: { ...base, surface: { ...base.surface!, showGoLive: false, canSwitchStream: false }, player: { ...live, mode: 'vod', channelId: null, title: 'The long way home', timeline: null, position: 1834, duration: 6120, buffered: 1900 } } },
};
export const NothingPlaying: Story = { args: { snapshot: { ...base, surface: null, route: '/guide', view: 'other', player: idleState() } } };
export const Reconnecting: Story = { args: { status: 'offline', snapshot: base } };
export const Multiview: Story = { args: { snapshot: wall } };
export const CommandCenter: Story = { args: { snapshot: center } };
export const GuideSheet: Story = { args: { snapshot: base, sheet: 'guide' } };
export const AudioSheet: Story = { args: { snapshot: base, sheet: 'audio' } };
export const StreamSheet: Story = { args: { snapshot: base, sheet: 'stream' } };
export const InfoSheet: Story = { args: { snapshot: base, sheet: 'info' } };
export const KeypadSheet: Story = { args: { snapshot: base, sheet: 'keypad' } };
export const PickerSheet: Story = { args: { snapshot: wall, sheet: 'picker' } };
