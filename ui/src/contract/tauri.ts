import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

import { BackendError, type Backend } from './backend';

export const tauriBackend: Backend = {
  async call(command, ...args) {
    try {
      return await invoke(command, args[0]);
    } catch (error) {
      throw BackendError.from(error);
    }
  },

  on(event, handler) {
    const listening = listen(event, ({ payload }) => {
      handler(payload as Parameters<typeof handler>[0]);
    });
    return () => {
      void listening.then((stop) => {
        stop();
      });
    };
  },

  // The shell serves this address and refuses anything that is not art from a known speaker.
  artUrl: (art) => `http://art.localhost/${encodeURIComponent(art)}`,
};
