import { describe, expect, it } from 'vitest';
import { isRemoteCall, REMOTE_CALLS } from './protocol';
import { viewOf } from '../features/remote/bridge';
import { resolveImg, setRemoteImages } from '../lib/dlimg';

describe('remote allowlist', () => {
  it('accepts read-only catalog calls', () => {
    expect(isRemoteCall('list_channels')).toBe(true);
    expect(isRemoteCall('get_channel_streams')).toBe(true);
  });

  it('refuses anything that plays, writes or reaches secrets', () => {
    for (const cmd of ['play_channel', 'player_command', 'set_setting', 'add_source', 'remote_send', 'remote_set_enabled', 'command_center_save', 'switch_stream', '__proto__', 'toString']) {
      expect(isRemoteCall(cmd)).toBe(false);
    }
    expect(REMOTE_CALLS.some((c) => /^(play|set|add|remove|delete|remote)_/.test(c))).toBe(false);
  });
});

describe('viewOf', () => {
  it('maps routes to remote views', () => {
    expect(viewOf('/player')).toBe('player');
    expect(viewOf('/multiview')).toBe('multiview');
    expect(viewOf('/multiview/sports')).toBe('command');
    expect(viewOf('/multiview/c/12')).toBe('command');
    expect(viewOf('/guide')).toBe('other');
  });
});

describe('remote images', () => {
  it('loads dlimg images from the remote server', () => {
    setRemoteImages();
    expect(resolveImg('dlimg://abc/64', true)).toBe('/img/abc/64');
    expect(resolveImg('data:image/png;base64,x', false)).toBe('data:image/png;base64,x');
  });
});
