// Draws the whole interface over a pretend household.
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';

import { App } from '../src/App';
import { type AppWindow, BackendContext } from '../src/contract';
import { type MockBackend, createMockBackend } from '../src/contract/mock';

export function show(window: AppWindow = 'main', backend: MockBackend = createMockBackend()) {
  // Every test starts without a remembered room.
  try {
    globalThis.window.localStorage.clear();
  } catch {
    // No storage in this environment: nothing to forget.
  }
  const user = userEvent.setup();
  const view = render(
    <BackendContext value={backend}>
      <App window={window} />
    </BackendContext>,
  );
  return { backend, user, ...view };
}

/** The commands sent since the start, without the ones that only read. */
export const sent = (backend: MockBackend) =>
  backend.calls.filter(({ command }) => !/^(get|list)_/.test(command));

export async function open(user: ReturnType<typeof userEvent.setup>, view: string) {
  const nav = await screen.findByRole('navigation', { name: 'Views' });
  const button = [...nav.querySelectorAll('button')].find((each) => each.textContent === view);
  if (!button) throw new Error(`no view called ${view}`);
  await user.click(button);
}
