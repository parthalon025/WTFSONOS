import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

import { currentWindow } from '.';
import { BackendError, type Backend, type EventName } from './backend';
import type { AppPage, Events } from './bindings';

const PAGES: readonly string[] = ['rooms', 'music', 'alarms', 'settings'] satisfies AppPage[];

/**
 * The page the tray menu opened this window for. It comes in the address, because a window that is
 * still loading cannot hear the `navigate` event.
 */
function firstPage(): AppPage | null {
  const page = new URLSearchParams(window.location.search).get('page');
  return page !== null && PAGES.includes(page) ? (page as AppPage) : null;
}

export const tauriBackend: Backend = {
  async call(command, ...args) {
    try {
      return await invoke(command, args[0]);
    } catch (error) {
      throw BackendError.from(error);
    }
  },

  on<K extends EventName>(event: K, handler: (payload: Events[K]) => void) {
    // The target keeps out what the shell sends to another window only, such as `navigate`.
    const listening = listen<Events[K]>(
      event,
      ({ payload }) => {
        handler(payload);
      },
      {
        target: currentWindow(),
      },
    );
    const page = event === 'navigate' ? firstPage() : null;
    if (page) handler(page as Events[K]);
    return () => {
      void listening.then((stop) => {
        stop();
      });
    };
  },

  // The shell serves this address and refuses anything that is not art from a known speaker.
  artUrl: (art) => `http://art.localhost/${encodeURIComponent(art)}`,
};
