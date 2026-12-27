import { createContext, use } from 'react';

import type { Backend } from './backend';
import type { AppWindow } from './bindings';

export * from './backend';
export type * from './bindings';

export const BackendContext = createContext<Backend | null>(null);

export function useBackend(): Backend {
  const backend = use(BackendContext);
  if (!backend) throw new Error('useBackend needs a BackendContext around it');
  return backend;
}

/** The real backend inside the app. In a browser during development, the mock. */
export async function connect(): Promise<Backend> {
  if (import.meta.env.DEV && !('__TAURI_INTERNALS__' in window)) {
    const mock = (await import('./mock')).createMockBackend();
    // A script loaded before the page can arrange the pretend household, for screenshots.
    (window as { mockSetup?: (backend: typeof mock) => void }).mockSetup?.(mock);
    return mock;
  }
  return (await import('./tauri')).tauriBackend;
}

/** Which window this page is in. The shell opens `index.html?window=flyout`, `main` or `mini`. */
export function currentWindow(search = window.location.search): AppWindow {
  const name = new URLSearchParams(search).get('window');
  return name === 'flyout' || name === 'mini' ? name : 'main';
}
