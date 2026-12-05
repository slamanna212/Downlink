import type { Meta, StoryObj } from '@storybook/react-vite';
import { setBackend } from '../../api/ipc';
import { createMockBackend } from '../../api/ipc.mock';
import type { PlayerState } from '../../api/types';
import { StreamInfo } from './StreamInfo';

// Stream info panel over the video (I). The mock backend pushes 1 Hz stats with RTX Super Resolution
// and RTX HDR on, so the RTX Video section shows.
const player = {
  state: 'Playing', mode: 'live', channelId: 9, position: null, duration: null, buffered: null, seekable: false,
  volume: 100, muted: false, hwdecCurrent: 'd3d11va', videoCodec: 'h264', width: 1920, height: 1080, waitingOn: null, reconnecting: false,
  error: null, transitionedAt: 0, programme: null, title: null, mediaId: null, resumeAt: null, tracks: [], timeline: null,
} as PlayerState;

function Panel({ state }: { state: PlayerState['state'] }) {
  setBackend(createMockBackend());
  return (
    <div style={{ position: 'relative', height: 820, background: 'var(--dl-letterbox)' }}>
      <StreamInfo player={{ ...player, state }} sourceName="Demo server" channel={{ id: 9, number: 9, name: 'Tidepool Nature' } as never} onClose={() => undefined} />
    </div>
  );
}

const meta: Meta<typeof Panel> = { title: 'Player/StreamInfo', component: Panel, args: { state: 'Playing' } };
export default meta;
type Story = StoryObj<typeof Panel>;

/** Playing: green health line, headline numbers, buffer graph, all sections. */
export const Playing: Story = {};
/** Buffering: amber health line. */
export const Buffering: Story = { args: { state: 'Buffering' } };
/** Failed: red health line. */
export const Failed: Story = { args: { state: 'Failed' } };
/** Paused: neutral health line. */
export const Paused: Story = { args: { state: 'Paused' } };
