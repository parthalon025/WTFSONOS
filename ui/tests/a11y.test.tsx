// axe over every view, window and state. Colour contrast needs a real browser, so it is not checked
// here.
import { screen, within } from '@testing-library/react';
import axe from 'axe-core';
import { expect, test } from 'vitest';

import { createMockBackend } from '../src/contract/mock';
import { open, show } from './show';

// jsdom has no canvas, which axe asks for when it looks at icons.
HTMLCanvasElement.prototype.getContext = () => null;

async function violations() {
  const { violations } = await axe.run(document.body, {
    rules: { 'color-contrast': { enabled: false } },
  });
  return violations.map(({ id, nodes }) => `${id}: ${nodes.map((node) => node.html).join(' ')}`);
}

/** Waits until nothing says it is loading. */
async function settled() {
  await screen.findByRole('heading', { level: 2 });
  await new Promise((resolve) => setTimeout(resolve, 0));
}

test.each(['Rooms', 'Now playing', 'Queue', 'Music', 'Sound', 'Alarms', 'Presets', 'PC sound', 'Settings'])(
  'the full window: %s',
  async (view) => {
    const { user } = show();
    await open(user, view);
    await settled();
    expect(await violations()).toEqual([]);
  },
);

test.each(['Playlists', 'Radio', 'Library', 'Paste a link', 'Recent'])('music: %s', async (name) => {
  const { user } = show();
  await open(user, 'Music');
  await user.click(screen.getByRole('button', { name }));
  await settled();
  expect(await violations()).toEqual([]);
});

test.each(['Rooms', 'Hotkeys', 'Assistants', 'About', 'Diagnostics'])('settings: %s', async (name) => {
  const { user } = show();
  await open(user, 'Settings');
  const tabs = within(screen.getByRole('navigation', { name: 'Settings sections' }));
  await user.click(tabs.getByRole('button', { name }));
  if (name === 'Rooms') await user.click(await screen.findByRole('button', { name: 'Set up Workshop' }));
  await settled();
  expect(await violations()).toEqual([]);
});

test('open panels, forms and a question', async () => {
  const { user } = show();
  await user.click(await screen.findByRole('button', { name: 'Group Workshop' }));
  await user.click(screen.getByRole('button', { name: 'New announcement' }));
  expect(await violations()).toEqual([]);
  await open(user, 'Alarms');
  await user.click(screen.getByRole('button', { name: 'New alarm' }));
  expect(await violations()).toEqual([]);
  await open(user, 'Queue');
  await user.click(await screen.findByRole('button', { name: 'Clear' }));
  expect(await violations()).toEqual([]);
});

test('the first steps', async () => {
  const backend = createMockBackend();
  await backend.call('change_setting', { change: { setting: 'welcomed', value: false } });
  const { user } = show('flyout', backend);
  for (const button of ['Next', 'Next', 'Done']) {
    await user.click(await screen.findByRole('button', { name: button }));
    expect(await violations()).toEqual([]);
  }
});

test.each(['flyout', 'mini'] as const)('the %s', async (window) => {
  show(window);
  await screen.findAllByRole('slider');
  expect(await violations()).toEqual([]);
});

test.each(['upnpDisabled', 'noSpeakers'] as const)('when %s', async (kind) => {
  const backend = createMockBackend();
  backend.stub('get_cached_system', () => null);
  backend.fail('get_system', { kind, message: 'It failed.', nextStep: 'Do this.' });
  show('main', backend);
  await settled();
  expect(await violations()).toEqual([]);
});
