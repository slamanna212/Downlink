import { StrictMode } from 'react';
import { render } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import type { PlayerSurfaceState } from '../../remote/protocol';
import { useRemotePlayerSurface, useRemoteStore } from './surface';

const state: PlayerSurfaceState = {
  infoOpen: false, canRestart: true, canSkip: true, showGoLive: false, behindLive: 0, canSwitchStream: true, sourceName: 'Home', pendingUtc: null,
};
const noop = () => undefined;

function Player() {
  useRemotePlayerSurface(state, { seekBy: noop, seekTo: noop, goLive: noop, setInfo: noop });
  return null;
}

describe('remote player surface', () => {
  it('stays published when React mounts the player twice (StrictMode)', () => {
    useRemoteStore.setState({ clients: 1, player: null });
    const { unmount } = render(
      <StrictMode>
        <Player />
      </StrictMode>,
    );
    expect(useRemoteStore.getState().player?.canSwitchStream).toBe(true);
    unmount();
    expect(useRemoteStore.getState().player).toBeNull();
  });
});
