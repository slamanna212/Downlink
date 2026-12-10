import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it } from 'vitest';
import { App } from '../../app/App';
import { createTestRouter } from '../../app/routes';
import { createQueryClient } from '../../api/queries';
import { invoke, setBackend } from '../../api/ipc';
import { createMockBackend } from '../../api/ipc.mock';
import { discordPrefs } from './DiscordSection';

beforeEach(() => {
  window.matchMedia ??= ((q: string) => ({ matches: false, media: q, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, dispatchEvent: () => false, onchange: null })) as never;
  window.ResizeObserver ??= class { observe() {} unobserve() {} disconnect() {} } as never;
  setBackend(createMockBackend());
});

describe('Settings → Discord', () => {
  it('defaults to on, full details, with the button', () => {
    expect(discordPrefs({})).toEqual({ discordPresence: true, discordPresenceHideDetails: false, discordPresenceButton: true });
  });

  it('turning presence off saves it and disables the options below', async () => {
    const user = userEvent.setup();
    render(<App router={createTestRouter(['/settings/discord'])} client={createQueryClient()} />);
    const enable = await screen.findByRole('switch', { name: 'Show activity on Discord' });
    expect(enable).toBeChecked();
    expect(screen.getByRole('switch', { name: 'Hide what you’re watching' })).toBeEnabled();
    await user.click(enable);
    await waitFor(() => expect(screen.getByRole('switch', { name: 'Hide what you’re watching' })).toBeDisabled());
    expect(screen.getByRole('switch', { name: 'Show “Get Downlink” button' })).toBeDisabled();
    const saved = await invoke('get_settings', {});
    expect(saved.discordPresence).toBe(false);
  });
});
