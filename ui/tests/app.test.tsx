import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { expect, test } from 'vitest';

import { App } from '../src/App';
import { BackendContext, currentWindow } from '../src/contract';
import { type MockBackend, createMockBackend } from '../src/contract/mock';

function show(backend: MockBackend = createMockBackend()) {
  render(
    <BackendContext value={backend}>
      <App />
    </BackendContext>,
  );
  return backend;
}

test('shows every room and what it plays', async () => {
  show();
  expect(await screen.findByText('Workshop')).toBeInTheDocument();
  expect(screen.getAllByRole('listitem')).toHaveLength(6);
  expect(screen.getByText('Track 2')).toBeInTheDocument();
});

test('a click pauses the room, and the screen follows the event', async () => {
  const backend = show();
  await userEvent.click(await screen.findByRole('button', { name: 'Pause Workshop' }));
  expect(backend.calls.at(-1)).toEqual({ command: 'pause', args: { room: 'workshop' } });
  expect(await screen.findByRole('button', { name: 'Play Workshop' })).toBeInTheDocument();
});

test('an error says what happened and what to do', async () => {
  const backend = createMockBackend();
  backend.fail('get_system', { kind: 'upnpDisabled', message: 'UPnP is off.', nextStep: 'Turn it on.' });
  show(backend);
  expect(await screen.findByRole('alert')).toHaveTextContent('UPnP is off. Turn it on.');
});

test('the address says which window this is', () => {
  expect(currentWindow('?window=flyout')).toBe('flyout');
  expect(currentWindow('?window=mini')).toBe('mini');
  expect(currentWindow('')).toBe('main');
});
