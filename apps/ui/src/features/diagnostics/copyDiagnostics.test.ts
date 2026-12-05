import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type * as IpcModule from '../../api/ipc';

const invoke = vi.fn();
vi.mock('../../api/ipc', async (orig) => ({ ...(await orig<typeof IpcModule>()), invoke: (...a: unknown[]) => invoke(...a) }));

async function fresh() {
  vi.resetModules();
  return import('./copyDiagnostics');
}

describe('copyDiagnostics', () => {
  const writeText = vi.fn();
  beforeEach(() => {
    invoke.mockReset();
    writeText.mockReset();
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
  });
  afterEach(() => vi.restoreAllMocks());

  it('copies the prefetched bundle', async () => {
    const { copyDiagnostics, prefetchDiagnostics } = await fresh();
    invoke.mockResolvedValue({ app: '1.0' });
    await prefetchDiagnostics();
    writeText.mockResolvedValue(undefined);
    expect(await copyDiagnostics()).toBeNull();
    expect(writeText).toHaveBeenCalledWith(JSON.stringify({ app: '1.0' }, null, 2));
  });

  it('falls back to a selection copy when the Clipboard API refuses', async () => {
    const { copyDiagnostics } = await fresh();
    invoke.mockResolvedValue({ app: '1.0' });
    writeText.mockRejectedValue(new Error('NotAllowedError'));
    const exec = vi.fn(() => true);
    Object.defineProperty(document, 'execCommand', { value: exec, configurable: true });
    expect(await copyDiagnostics()).toBeNull();
    expect(exec).toHaveBeenCalledWith('copy');
  });

  it('reports why when both copy paths fail, or the bundle cannot be fetched', async () => {
    let m = await fresh();
    invoke.mockResolvedValue({});
    writeText.mockRejectedValue(new Error('no'));
    Object.defineProperty(document, 'execCommand', { value: () => false, configurable: true });
    expect((await m.copyDiagnostics())?.message).toBe('Couldn’t put diagnostics on the clipboard.');
    m = await fresh();
    invoke.mockRejectedValue({ code: 'local', message: 'Database is locked.', retryAfter: null });
    expect((await m.copyDiagnostics())?.message).toBe('Database is locked.');
  });
});
