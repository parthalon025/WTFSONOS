import { emit } from '@tauri-apps/api/event';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';

import { tauriBackend } from '../src/contract/tauri';

afterEach(() => {
  clearMocks();
  window.history.replaceState(null, '', '/');
});

test('a command is sent with its name and arguments', async () => {
  const ipc = vi.fn(() => 25);
  mockIPC(ipc);
  await expect(tauriBackend.call('set_room_volume', { room: 'r', level: 25 })).resolves.toBe(25);
  expect(ipc).toHaveBeenCalledWith('set_room_volume', { room: 'r', level: 25 });
});

test('a rejection keeps its report, and anything else becomes one', async () => {
  const report = { kind: 'unreachable', message: 'No answer.', nextStep: 'Check the power.' };
  mockIPC((command) => {
    // eslint-disable-next-line @typescript-eslint/only-throw-error -- this is how Tauri rejects
    throw command === 'play' ? report : 'unknown command';
  });
  await expect(tauriBackend.call('play', { room: 'r' })).rejects.toMatchObject({ report });
  await expect(tauriBackend.call('discover')).rejects.toMatchObject({ report: { kind: 'system' } });
});

test('events reach the handler until it stops listening', async () => {
  mockIPC(() => undefined, { shouldMockEvents: true });
  const handler = vi.fn();
  const stop = tauriBackend.on('navigate', handler);
  await vi.waitFor(async () => {
    await emit('navigate', 'alarms');
    expect(handler).toHaveBeenCalledWith('alarms');
  });
  stop();
});

test('a window listens for itself, so that another one cannot turn its page', () => {
  window.history.replaceState(null, '', '/index.html?window=flyout');
  const ipc = vi.fn(() => 1);
  mockIPC(ipc);
  tauriBackend.on('navigate', vi.fn());
  expect(ipc).toHaveBeenCalledWith(
    'plugin:event|listen',
    expect.objectContaining({ event: 'navigate', target: { kind: 'AnyLabel', label: 'flyout' } }),
  );
});

test('a new window starts on the page it was opened for', () => {
  mockIPC(() => undefined, { shouldMockEvents: true });
  const pages = (address: string) => {
    window.history.replaceState(null, '', address);
    const handler = vi.fn();
    tauriBackend.on('navigate', handler);
    return handler.mock.calls;
  };
  expect(pages('/index.html?window=main&page=alarms')).toEqual([['alarms']]);
  expect(pages('/index.html?window=main')).toEqual([]);
  expect(pages('/index.html?window=main&page=nonsense')).toEqual([]);
});

test('art is loaded from the proxy only', () => {
  expect(tauriBackend.artUrl('a/b?c')).toBe('http://art.localhost/a%2Fb%3Fc');
});
