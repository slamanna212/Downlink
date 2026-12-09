import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it } from 'vitest';
import { App } from '../../app/App';
import { createTestRouter } from '../../app/routes';
import { createQueryClient } from '../../api/queries';
import { invoke, setBackend } from '../../api/ipc';
import { createMockBackend } from '../../api/ipc.mock';

beforeEach(() => {
  window.matchMedia ??= ((q: string) => ({ matches: false, media: q, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, dispatchEvent: () => false, onchange: null })) as never;
  window.ResizeObserver ??= class { observe() {} unobserve() {} disconnect() {} } as never;
  setBackend(createMockBackend());
});

const renderGuide = () => render(<App router={createTestRouter(['/settings/guide'])} client={createQueryClient()} />);

describe('Settings → Guide', () => {
  it('turns a badge and a genre on and off', async () => {
    const user = userEvent.setup();
    renderGuide();
    const premieres = await screen.findByRole('switch', { name: 'Premieres' });
    expect(premieres).toBeChecked();
    await user.click(premieres);
    await waitFor(async () => expect((await invoke('get_settings', {})).guide?.badges?.premiere).toBe(false));

    const comedy = screen.getByRole('switch', { name: 'Color Comedy programs' });
    expect(comedy).not.toBeChecked();
    await user.click(comedy);
    await waitFor(async () => expect((await invoke('get_settings', {})).guide?.genres?.comedy?.enabled).toBe(true));
    // Earlier changes are kept (the whole guide object is saved each time).
    expect((await invoke('get_settings', {})).guide?.badges?.premiere).toBe(false);
  });

  it('disables the per-badge switches when badges are off', async () => {
    const user = userEvent.setup();
    renderGuide();
    await user.click(await screen.findByRole('switch', { name: 'Show program badges' }));
    await waitFor(() => expect(screen.getByRole('switch', { name: 'New episodes' })).toBeDisabled());
  });

  it('adds and removes a custom rule', async () => {
    const user = userEvent.setup();
    renderGuide();
    await user.type(await screen.findByRole('textbox', { name: 'Category contains' }), 'Curling');
    await user.click(screen.getByRole('button', { name: 'Add rule' }));
    await waitFor(async () => expect((await invoke('get_settings', {})).guide?.genreRules).toEqual([{ match: 'Curling', genre: 'sports' }]));
    await user.click(await screen.findByRole('button', { name: 'Remove the rule for “Curling”' }));
    await waitFor(async () => expect((await invoke('get_settings', {})).guide?.genreRules).toEqual([]));
  });
});
