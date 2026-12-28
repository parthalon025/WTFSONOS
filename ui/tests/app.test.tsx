// What a person sees and what reaches the speakers: rooms, playing, the queue and music.
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { expect, test } from 'vitest';

import { App } from '../src/App';
import { BackendContext, currentWindow } from '../src/contract';
import { createMockBackend } from '../src/contract/mock';
import { playlists } from '../src/contract/mock/data';
import { open, sent, show } from './show';

const card = async (name: string) => {
  const title = await screen.findByRole('button', { name: new RegExp(`^${name} ?(Nothing|Playing|Paused)`) });
  const item = title.closest('li');
  if (!item) throw new Error(`no card for ${name}`);
  return within(item);
};

test('shows every room, and a click pauses the one playing', async () => {
  const { backend, user } = show();
  for (const room of ['Boathouse', 'Cinema', 'Greenhouse', 'Lighthouse', 'Observatory', 'Workshop']) {
    expect(await screen.findByRole('slider', { name: `Volume, ${room}` })).toBeInTheDocument();
  }
  await user.click((await card('Workshop')).getByRole('button', { name: 'Pause Workshop' }));
  expect(sent(backend).at(-1)).toEqual({ command: 'pause', args: { room: 'workshop' } });
  expect((await card('Workshop')).getByRole('button', { name: 'Play Workshop' })).toBeInTheDocument();
});

test('volume moves by slider, button, wheel and mute', async () => {
  const { backend, user } = show();
  const slider = await screen.findByRole('slider', { name: 'Volume, Workshop' });

  await user.click(screen.getByRole('button', { name: 'Volume, Workshop: up' }));
  expect(sent(backend).at(-1)).toEqual({
    command: 'adjust_room_volume',
    args: { room: 'workshop', delta: 2 },
  });
  await waitFor(() => {
    expect(slider).toHaveValue('22');
  });

  fireEvent.change(slider, { target: { value: '40' } });
  await waitFor(() => {
    expect(sent(backend).at(-1)).toEqual({
      command: 'set_room_volume',
      args: { room: 'workshop', level: 40 },
    });
  });

  fireEvent.wheel(slider, { deltaY: 100 });
  await waitFor(() => {
    expect(sent(backend).at(-1)).toEqual({
      command: 'adjust_room_volume',
      args: { room: 'workshop', delta: -2 },
    });
  });

  await user.click(screen.getByRole('button', { name: 'Mute Workshop' }));
  expect(screen.getByRole('button', { name: 'Mute Workshop' })).toHaveAttribute('aria-pressed', 'true');
});

test('a volume set elsewhere shows, even when it is the one the slider started from', async () => {
  const { backend } = show();
  const slider = await screen.findByRole('slider', { name: 'Volume, Workshop' });
  fireEvent.change(slider, { target: { value: '40' } });
  await waitFor(() => {
    expect(slider).toHaveValue('40');
  });
  await act(() => backend.call('set_room_volume', { room: 'workshop', level: 20 }));
  expect(slider).toHaveValue('20');
});

test('tick rooms to group them, then move the group volume, save the group and ungroup', async () => {
  const { backend, user } = show();
  await user.click((await card('Workshop')).getByRole('button', { name: 'Group Workshop' }));
  const editor = await card('Workshop');
  expect(editor.getByRole('checkbox', { name: 'Workshop' })).toBeDisabled();
  await user.click(editor.getByRole('checkbox', { name: 'Greenhouse' }));
  await user.click(editor.getByRole('button', { name: 'Apply' }));
  expect(sent(backend).at(-1)).toEqual({
    command: 'set_group_members',
    args: { coordinator: 'workshop', members: ['workshop', 'greenhouse'] },
  });

  const group = await screen.findByRole('slider', { name: 'Volume, group Workshop + Greenhouse' });
  fireEvent.focus(group);
  fireEvent.change(group, { target: { value: '30' } });
  await waitFor(() => {
    expect(sent(backend).map(({ command }) => command)).toContain('set_group_volume');
  });
  expect(sent(backend).map(({ command }) => command)).toContain('begin_group_volume');

  await user.click((await card('Workshop \\+ Greenhouse')).getByRole('button', { name: /^Group / }));
  await user.type(screen.getByRole('textbox', { name: 'Save this group as' }), 'Downstairs');
  await user.click(screen.getByRole('button', { name: 'Save group' }));
  const saved = await screen.findByRole('region', { name: 'Saved groups' });
  expect(within(saved).getByText('Downstairs')).toBeInTheDocument();

  await user.click(screen.getByRole('button', { name: 'Ungroup all' }));
  await user.click(within(saved).getByRole('button', { name: 'Use Downstairs' }));
  expect(
    await screen.findByRole('slider', { name: 'Volume, group Workshop + Greenhouse' }),
  ).toBeInTheDocument();

  // There is no way back, so it asks, as Presets does for the same thing.
  await user.click(within(saved).getByRole('button', { name: 'Delete Downstairs' }));
  expect(sent(backend).map(({ command }) => command)).not.toContain('delete_preset');
  await user.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Delete' }));
  expect(sent(backend).at(-1)?.command).toBe('delete_preset');
  await waitFor(() => {
    expect(screen.queryByText('Downstairs')).not.toBeInTheDocument();
  });
});

test('music moves to another room', async () => {
  const { backend, user } = show();
  await user.click((await card('Workshop')).getByRole('button', { name: 'Group Workshop' }));
  await user.selectOptions(screen.getByRole('combobox', { name: 'Move music to' }), 'Boathouse');
  await user.click(screen.getByRole('button', { name: 'Move' }));
  expect(sent(backend).at(-1)).toEqual({
    command: 'move_playback',
    args: { from: 'workshop', to: 'boathouse', keepSourceJoined: false },
  });
});

test('now playing offers only what the source allows', async () => {
  const { backend, user } = show();
  await open(user, 'Now playing');
  expect(screen.getByRole('heading', { name: 'Track 2' })).toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: 'Next track' }));
  expect(await screen.findByRole('heading', { name: 'Track 3' })).toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: 'Repeat: off' }));
  const all = await screen.findByRole('button', { name: 'Repeat: all' });
  expect(all).toHaveAttribute('aria-pressed', 'true');
  const icon = all.innerHTML;
  await user.click(all);
  expect((await screen.findByRole('button', { name: 'Repeat: one track' })).innerHTML).not.toBe(icon);
  // Going through the choices sets nothing.
  await user.selectOptions(screen.getByRole('combobox', { name: 'Sleep timer' }), '15 minutes');
  await user.selectOptions(screen.getByRole('combobox', { name: 'Sleep timer' }), '30 minutes');
  expect(sent(backend).map(({ command }) => command)).not.toContain('set_sleep_timer');
  await user.click(screen.getByRole('button', { name: 'Start timer' }));
  expect(await screen.findByRole('combobox', { name: 'Sleep timer: 30:00 left' })).toBeInTheDocument();

  // A line-in has nothing to skip or shuffle.
  await user.click(screen.getByRole('button', { name: 'Line-in: Workshop' }));
  expect(await screen.findByRole('heading', { name: 'Turntable' })).toBeInTheDocument();
  expect(screen.queryByRole('button', { name: 'Next track' })).not.toBeInTheDocument();
  expect(screen.queryByRole('button', { name: 'Shuffle' })).not.toBeInTheDocument();
  expect(screen.queryByRole('button', { name: 'TV' })).not.toBeInTheDocument();

  await user.selectOptions(screen.getByRole('combobox', { name: 'Room' }), 'Cinema');
  await user.click(screen.getByRole('button', { name: 'TV' }));
  expect(sent(backend).at(-1)).toEqual({
    command: 'switch_source',
    args: { room: 'cinema', source: { kind: 'tv' } },
  });
});

test('the queue can be reordered, trimmed, saved and cleared', async () => {
  const { backend, user } = show();
  await open(user, 'Queue');
  const titles = () =>
    within(screen.getByRole('list', { name: 'Queue' }))
      .getAllByRole('listitem')
      .map((row) => row.querySelector('.title')?.textContent);
  await screen.findByRole('list', { name: 'Queue' });

  await user.click(screen.getByRole('button', { name: 'Move Track 1 down' }));
  await waitFor(() => {
    expect(titles().slice(0, 2)).toEqual(['Track 2', 'Track 1']);
  });
  await user.click(screen.getByRole('checkbox', { name: 'Select Track 2' }));
  await user.click(screen.getByRole('checkbox', { name: 'Select Track 3' }));
  await user.click(screen.getByRole('button', { name: 'Remove selected' }));
  await waitFor(() => {
    expect(titles()).toHaveLength(10);
  });

  await user.click(screen.getByRole('button', { name: 'Save as playlist' }));
  await user.type(screen.getByRole('textbox', { name: 'Playlist name' }), 'Keepers');
  await user.click(screen.getByRole('button', { name: 'Save' }));
  expect(await screen.findByText('Saved Keepers.')).toBeInTheDocument();

  await user.click(screen.getByRole('button', { name: 'Clear' }));
  const question = screen.getByRole('dialog', { name: 'Clear the queue?' });
  expect(sent(backend).map(({ command }) => command)).not.toContain('clear_queue');
  await user.click(within(question).getByRole('button', { name: 'Clear' }));
  expect(await screen.findByText('The queue is empty.')).toBeInTheDocument();
});

test('an edit of a list that changed elsewhere says so and reads it again', async () => {
  const { backend, user } = show();
  await open(user, 'Queue');
  await screen.findByRole('list', { name: 'Queue' });
  backend.fail('move_in_queue', {
    kind: 'listChanged',
    message: 'The list changed while you were editing it.',
    nextStep: 'Refresh and try again.',
  });
  const reads = () => backend.calls.filter(({ command }) => command === 'get_queue').length;
  const before = reads();
  await user.click(screen.getByRole('button', { name: 'Move Track 1 down' }));
  expect(await screen.findByRole('alert')).toHaveTextContent('Refresh and try again.');
  await waitFor(() => {
    expect(reads()).toBeGreaterThan(before);
  });
});

test('favorites play in the chosen room', async () => {
  const { backend, user } = show();
  await open(user, 'Music');
  await user.click(await screen.findByRole('button', { name: 'Play Placeholder Radio in Workshop' }));
  expect(sent(backend).at(-1)).toEqual({
    command: 'play_item',
    args: { room: 'workshop', item: 'FV:2/1', mode: 'replace' },
  });
  await user.click(screen.getByRole('button', { name: 'More for Test & Measure' }));
  await user.click(screen.getByRole('button', { name: 'Add to queue' }));
  expect(sent(backend).at(-1)?.args).toMatchObject({ item: 'FV:2/2', mode: 'add' });
});

test('playlists are created, renamed and deleted', async () => {
  const { user } = show();
  await open(user, 'Music');
  await user.click(screen.getByRole('button', { name: 'Playlists' }));
  await user.type(screen.getByRole('textbox', { name: 'New playlist' }), 'Late');
  await user.click(screen.getByRole('button', { name: 'Create' }));
  await user.click(await screen.findByRole('button', { name: /^Late/ }));
  expect(await screen.findByText(/This playlist is empty/)).toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: 'Rename' }));
  const name = screen.getByRole('textbox', { name: 'New name' });
  await user.clear(name);
  await user.type(name, 'Later');
  await user.click(screen.getByRole('button', { name: 'Save name' }));
  expect(await screen.findByRole('heading', { name: 'Later' })).toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: 'Delete' }));
  await user.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Delete' }));
  expect(await screen.findByRole('list', { name: 'Playlists' })).not.toHaveTextContent('Later');
});

test('radio, library, search, links and history', async () => {
  const { backend, user } = show();
  await open(user, 'Music');

  await user.click(screen.getByRole('button', { name: 'Radio' }));
  await user.type(screen.getByRole('textbox', { name: 'Name' }), 'Harbour FM');
  await user.type(screen.getByRole('textbox', { name: 'Stream address' }), 'https://radio.example.com/live');
  await user.click(screen.getByRole('button', { name: 'Add station' }));
  expect(await screen.findByText('Harbour FM')).toBeInTheDocument();

  await user.click(screen.getByRole('button', { name: 'Library' }));
  await user.click(await screen.findByRole('button', { name: /^Artists/ }));
  await user.click(await screen.findByRole('button', { name: /^The Placeholders/ }));
  expect(await screen.findByRole('list', { name: 'The Placeholders' })).toHaveTextContent('Test & Measure');
  await user.click(screen.getByRole('button', { name: 'Back' }));
  await user.selectOptions(screen.getByRole('combobox', { name: 'Search in' }), 'Tracks');
  await user.type(screen.getByRole('searchbox', { name: 'Words' }), 'track 25');
  await user.click(screen.getByRole('button', { name: 'Search' }));
  expect(await screen.findByRole('list', { name: 'Search results' })).toHaveTextContent('Track 25');

  await user.click(screen.getByRole('button', { name: 'Paste a link' }));
  const link = screen.getByRole('textbox', { name: 'Link' });
  await user.type(link, 'https://tidal.com/album/1');
  await user.click(screen.getByRole('button', { name: 'Check link' }));
  expect(await screen.findByRole('alert')).toHaveTextContent('TIDAL is not linked');
  await user.clear(link);
  await user.type(link, 'https://open.spotify.com/album/1');
  await user.click(screen.getByRole('button', { name: 'Check link' }));
  // Nobody knows before playing whether someone signed in to the service.
  expect(await screen.findByText(/if Spotify is added in your Sonos app/)).toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: 'Play now' }));
  expect(sent(backend).at(-1)?.command).toBe('play_share_link');

  await user.click(screen.getByRole('button', { name: 'Recent' }));
  expect(await screen.findByRole('list', { name: 'Recently played' })).toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: 'Clear history' }));
  await user.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Clear' }));
  expect(await screen.findByText('Nothing played yet.')).toBeInTheDocument();
});

test('a long library list has pages', async () => {
  const { user } = show();
  await open(user, 'Music');
  await user.click(screen.getByRole('button', { name: 'Library' }));
  await user.click(await screen.findByRole('button', { name: /^Tracks/ }));
  expect(await screen.findByText('1–100 of 250')).toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: 'Next page' }));
  expect(await screen.findByText('101–200 of 250')).toBeInTheDocument();
});

test('a command that fails says what happened and what to do', async () => {
  const { backend, user } = show();
  backend.fail('pause', { kind: 'unreachable', message: 'No answer.', nextStep: 'Check the power.' });
  await user.click((await card('Workshop')).getByRole('button', { name: 'Pause Workshop' }));
  const alert = await screen.findByRole('alert');
  expect(alert).toHaveTextContent('No answer.Check the power.');
  await user.click(within(alert).getByRole('button', { name: 'Dismiss' }));
  expect(screen.queryByRole('alert')).not.toBeInTheDocument();
});

test('before the speakers answer, a first run welcomes and a later one shows the last rooms', async () => {
  const first = createMockBackend();
  first.stub('get_cached_system', () => null);
  first.stub('get_system', () => new Promise(() => {}));
  const view = show('main', first);
  expect(await screen.findByRole('heading', { name: 'Welcome to WTFSONOS' })).toBeInTheDocument();
  view.unmount();

  const later = createMockBackend();
  later.stub('get_system', () => new Promise(() => {}));
  show('main', later);
  expect(await screen.findByText('Showing the last known rooms. Updating…')).toBeInTheDocument();
  expect(screen.getByRole('slider', { name: 'Volume, Workshop' })).toBeInTheDocument();
});

test('with no speakers, one can be added by address', async () => {
  const backend = createMockBackend();
  backend.stub('get_cached_system', () => null);
  backend.stub('get_system', () => ({ rooms: [], groups: [], stale: false }));
  const { user } = show('main', backend);
  expect(await screen.findByRole('heading', { name: 'No speakers found' })).toBeInTheDocument();
  await user.type(screen.getByRole('textbox', { name: 'Speaker address' }), 'speaker.local');
  await user.click(screen.getByRole('button', { name: 'Add speaker' }));
  expect(sent(backend)).toContainEqual({ command: 'add_speaker', args: { address: 'speaker.local' } });
});

test('UPnP switched off explains how to switch it on', async () => {
  const backend = createMockBackend();
  backend.fail('get_system', {
    kind: 'upnpDisabled',
    message: 'Blocked.',
    nextStep: 'Turn on UPnP.',
  });
  const { user } = show('main', backend);
  expect(await screen.findByRole('heading', { name: 'UPnP is switched off' })).toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: 'Open Sonos help' }));
  expect(sent(backend).at(-1)).toEqual({
    command: 'open_external_page',
    args: { page: 'connectionSecurityHelp' },
  });
  backend.heal('get_system');
  await user.click(screen.getByRole('button', { name: 'Try again' }));
  expect(await screen.findByRole('heading', { name: 'Rooms' })).toBeInTheDocument();
});

test('losing the speakers keeps the rooms on screen and says so', async () => {
  const { backend } = show();
  await screen.findByRole('slider', { name: 'Volume, Workshop' });
  act(() => {
    backend.emit('connection-changed', {
      kind: 'unreachable',
      message: 'No answer.',
      nextStep: 'Check the network.',
    });
  });
  expect(screen.getByRole('alert')).toHaveTextContent('Offline');
  expect(screen.getByRole('slider', { name: 'Volume, Workshop' })).toBeInTheDocument();
  act(() => {
    backend.emit('connection-changed', null);
  });
  await waitFor(() => {
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });
});

test('the flyout keeps some views under More, and Escape hides it', async () => {
  const { backend, user } = show('flyout');
  await open(user, 'More');
  await user.click(screen.getByRole('button', { name: 'Alarms' }));
  expect(await screen.findByRole('heading', { name: 'Alarms' })).toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: 'Open the full window' }));
  expect(sent(backend).at(-1)).toEqual({ command: 'show_window', args: { window: 'main' } });
  await user.keyboard('{Escape}');
  expect(sent(backend).at(-1)).toEqual({ command: 'hide_window', args: { window: 'flyout' } });
});

test('the mini player plays, skips and changes volume', async () => {
  const { backend, user } = show('mini');
  expect(await screen.findByText('Track 2')).toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: 'Next track' }));
  expect(await screen.findByText('Track 3')).toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: 'Volume, Workshop: up' }));
  await user.click(screen.getByRole('button', { name: 'Close the mini player' }));
  expect(sent(backend).at(-1)).toEqual({ command: 'hide_window', args: { window: 'mini' } });
});

test('a hidden room is left out of the rooms and the picker', async () => {
  const backend = createMockBackend();
  await backend.call('change_setting', { change: { setting: 'hiddenRooms', value: ['boathouse'] } });
  show('main', backend);
  await screen.findByRole('slider', { name: 'Volume, Workshop' });
  await waitFor(() => {
    expect(screen.queryByRole('slider', { name: 'Volume, Boathouse' })).not.toBeInTheDocument();
  });
  expect(screen.queryByRole('option', { name: 'Boathouse' })).not.toBeInTheDocument();
  expect(screen.getByText(/Some rooms are hidden/)).toBeInTheDocument();
});

test('the tray menu can ask for a page', async () => {
  const { backend } = show();
  await screen.findByRole('heading', { name: 'Rooms' });
  act(() => {
    backend.emit('navigate', 'alarms');
  });
  expect(screen.getByRole('heading', { name: 'Alarms' })).toBeInTheDocument();
});

test('the address says which window this is', () => {
  expect(currentWindow('?window=flyout')).toBe('flyout');
  expect(currentWindow('?window=mini')).toBe('mini');
  expect(currentWindow('')).toBe('main');
});

/** What has the keyboard now, by its name. */
const focused = () =>
  document.activeElement?.getAttribute('aria-label') ?? document.activeElement?.textContent;

test('moving and removing queue tracks keeps the keyboard in the row', async () => {
  const { user } = show();
  await open(user, 'Queue');
  await screen.findByRole('list', { name: 'Queue' });
  const press = async (name: string) => {
    screen.getByRole('button', { name }).focus();
    await user.keyboard('{Enter}');
  };
  await press('Move Track 5 down');
  await waitFor(() => {
    expect(focused()).toBe('Move Track 5 down');
  });
  await user.keyboard('{Enter}');
  const rows = () => screen.getByRole('list', { name: 'Queue' }).querySelectorAll('.title');
  await waitFor(() => {
    expect(rows()[6]).toHaveTextContent('Track 5');
  });
  expect(focused()).toBe('Move Track 5 down');

  // At the end of the way, the other direction is what is left.
  await press('Move Track 2 up');
  await waitFor(() => {
    expect(focused()).toBe('Move Track 2 down');
  });
  await press('Remove Track 3');
  await waitFor(() => {
    expect(focused()).toBe('Remove Track 4');
  });
});

test('a playlist row stays open while it moves', async () => {
  const { user } = show();
  await open(user, 'Music');
  await user.click(screen.getByRole('button', { name: 'Playlists' }));
  await user.click(await screen.findByRole('button', { name: /^Morning/ }));
  await user.click(await screen.findByRole('button', { name: 'More for Track 3' }));
  for (const place of [3, 4]) {
    await user.click(screen.getByRole('button', { name: 'Move Track 3 down' }));
    await waitFor(() => {
      const titles = [...document.querySelectorAll('.list .title')].map((title) => title.textContent);
      expect(titles[place]).toBe('Track 3');
    });
    expect(document.querySelectorAll('.panel')).toHaveLength(1);
  }
  expect(focused()).toBe('Move Track 3 up');
});

test('a track is added to the playlist that is pressed, once', async () => {
  const { backend, user } = show();
  await open(user, 'Music');
  await user.click(await screen.findByRole('button', { name: 'More for Test & Measure' }));
  screen.getByRole('button', { name: 'Add to playlist' }).focus();
  await user.keyboard('{ArrowDown}{ArrowDown}{Enter}');
  const added = () => sent(backend).filter(({ command }) => command === 'add_to_playlist');
  expect(added()).toEqual([]);
  const lists = within(screen.getByRole('list', { name: 'Add Test & Measure to' }));
  await user.click(lists.getAllByRole('button')[1] ?? document.body);
  expect(added()).toHaveLength(1);
  expect(added()[0]?.args).toMatchObject({ playlist: 'SQ:2', item: 'FV:2/2' });
});

test('after radio the queue is one press away, also without a TV or a line-in', async () => {
  const backend = createMockBackend();
  const system = await backend.call('get_system');
  for (const room of system.rooms) Object.assign(room.capabilities, { tv: false, lineIn: false });
  backend.stub('get_system', () => system);
  const { user } = show('main', backend);
  await open(user, 'Now playing');
  await screen.findByRole('heading', { name: 'Track 2' });
  expect(screen.queryByRole('group', { name: 'Source' })).not.toBeInTheDocument();

  const radio = structuredClone(system);
  for (const group of radio.groups) group.playback.source = { kind: 'radio', name: 'Placeholder' };
  act(() => {
    backend.emit('system-changed', radio);
  });
  const sources = within(screen.getByRole('group', { name: 'Source' }));
  await user.click(sources.getByRole('button', { name: 'Queue' }));
  expect(sent(backend).at(-1)).toEqual({
    command: 'switch_source',
    args: { room: 'workshop', source: { kind: 'queue' } },
  });
});

test('a new default room wins over the room picked before, and a start forgets the pick', async () => {
  const { backend, user, unmount } = show();
  const picker = () => screen.findByRole('combobox', { name: 'Room' });
  await user.selectOptions(await picker(), 'Cinema');
  expect(await picker()).toHaveValue('cinema');
  await act(() => backend.call('change_setting', { change: { setting: 'defaultRoom', value: 'boathouse' } }));
  expect(await picker()).toHaveValue('boathouse');
  await user.selectOptions(await picker(), 'Cinema');
  unmount();

  // The app makes the flyout at every start. The other windows open later, and follow a pick.
  render(
    <BackendContext value={backend}>
      <App window="flyout" />
    </BackendContext>,
  );
  await waitFor(async () => {
    expect(await picker()).toHaveValue('boathouse');
  });
});

test('the arrow keys move a volume by the step from the settings', async () => {
  const backend = createMockBackend();
  await backend.call('change_setting', { change: { setting: 'volumeStep', value: 5 } });
  const { user } = show('main', backend);
  (await screen.findByRole('slider', { name: 'Volume, Boathouse' })).focus();
  await user.keyboard('{ArrowRight}{ArrowDown}');
  const steps = sent(backend).filter(({ command }) => command === 'adjust_room_volume');
  expect(steps.map(({ args }) => args)).toEqual([
    { room: 'boathouse', delta: 5 },
    { room: 'boathouse', delta: -5 },
  ]);
});

test('a key that could not do its work is explained in the window', async () => {
  const { backend } = show('flyout');
  await screen.findByRole('heading', { name: 'Rooms' });
  act(() => {
    backend.emit('action-failed', {
      kind: 'unreachable',
      message: 'No answer.',
      nextStep: 'Check the power.',
    });
  });
  expect(screen.getByRole('alert')).toHaveTextContent('No answer.Check the power.');
});

test.each(['upnpDisabled', 'noSpeakers'] as const)('More leads to the settings when %s', async (kind) => {
  const backend = createMockBackend();
  backend.stub('get_cached_system', () => null);
  backend.fail('get_system', { kind, message: 'It failed.', nextStep: 'Do this.' });
  const { user } = show('flyout', backend);
  await open(user, 'More');
  await user.click(screen.getByRole('button', { name: 'Settings' }));
  // The button that was pressed is gone, so the keyboard goes on from the heading.
  expect(screen.getByRole('heading', { name: 'Settings' })).toHaveFocus();
});

test('Escape clears a search before it closes the flyout', async () => {
  const { backend, user } = show('flyout');
  await open(user, 'Music');
  await user.click(screen.getByRole('button', { name: 'Library' }));
  await user.type(await screen.findByRole('searchbox', { name: 'Words' }), 'abc{Escape}');
  expect(sent(backend).map(({ command }) => command)).not.toContain('hide_window');
  await user.clear(screen.getByRole('searchbox', { name: 'Words' }));
  await user.keyboard('{Escape}');
  expect(sent(backend).at(-1)?.command).toBe('hide_window');
});

test('the first start shows the icon, the rooms and play, and can be skipped', async () => {
  const backend = createMockBackend();
  await backend.call('change_setting', { change: { setting: 'welcomed', value: false } });
  const first = show('flyout', backend);
  expect(await screen.findByRole('heading', { name: /beside the clock/ })).toBeInTheDocument();
  await first.user.click(screen.getByRole('button', { name: 'Next' }));
  // So that a screen reader says what the step is.
  expect(await screen.findByRole('heading', { name: 'Your 6 rooms are here' })).toHaveFocus();
  await first.user.click(screen.getByRole('button', { name: 'Next' }));
  expect(screen.getByText(/Windows asks whether to let WTFSONOS on your network/)).toBeInTheDocument();
  await first.user.click(screen.getByRole('button', { name: 'Pause Workshop' }));
  expect(sent(backend).at(-1)?.command).toBe('pause');
  await first.user.click(screen.getByRole('button', { name: 'Done' }));
  expect(await screen.findByRole('heading', { name: 'Rooms' })).toBeInTheDocument();
  expect(sent(backend).at(-1)?.args).toEqual({ change: { setting: 'welcomed', value: true } });
  first.unmount();

  // Once is enough, but the settings show it again.
  const { user } = show('main', backend);
  await open(user, 'Settings');
  await user.click(await screen.findByRole('button', { name: 'Show the first steps again' }));
  await user.click(screen.getByRole('button', { name: 'Skip' }));
  expect(await screen.findByRole('heading', { name: 'Rooms' })).toBeInTheDocument();
});

test('after coming back, the app says so once', async () => {
  const backend = createMockBackend();
  await backend.call('change_setting', { change: { setting: 'cameBack', value: true } });
  const { user } = show('flyout', backend);
  expect(await screen.findByRole('heading', { name: 'Back together' })).toBeInTheDocument();
  expect(screen.getByText('Everything is just as you left it.')).toBeInTheDocument();
  expect(screen.getByRole('button', { name: 'Open' })).toHaveFocus();
  expect(screen.getByRole('button', { name: 'Open' })).toHaveAccessibleDescription(
    'Back together Everything is just as you left it.',
  );

  await user.click(screen.getByRole('button', { name: 'Open' }));
  expect(await screen.findByRole('slider', { name: 'Volume, Workshop' })).toBeInTheDocument();
  await waitFor(() => {
    expect(sent(backend).at(-1)).toEqual({
      command: 'change_setting',
      args: { change: { setting: 'cameBack', value: false } },
    });
  });
  expect(screen.queryByRole('heading', { name: 'Back together' })).not.toBeInTheDocument();
});

test('a song from Apple Music in the queue can be added to favorites', async () => {
  const { backend, user } = show();
  await open(user, 'Queue');
  const add = await screen.findByRole('button', { name: 'Add Track 3 to favorites' });
  expect(screen.getAllByRole('button', { name: / to favorites$/ })).toHaveLength(1);
  await user.click(add);
  expect(sent(backend).at(-1)).toEqual({ command: 'add_favorite', args: { item: 'Q:0/3' } });
  expect(await screen.findByText('Track 3 added to favorites.')).toBeInTheDocument();
});

test('saving the queue says when songs were left out', async () => {
  const { backend, user } = show();
  await open(user, 'Queue');
  backend.stub('save_queue_as_playlist', () => ({
    playlist: playlists()[0] ?? expect.fail('no playlist'),
    queued: 134,
    saved: 130,
  }));
  await user.click(await screen.findByRole('button', { name: 'Save as playlist' }));
  await user.type(screen.getByRole('textbox', { name: 'Playlist name' }), 'Keepers');
  await user.click(screen.getByRole('button', { name: 'Save' }));
  expect(await screen.findByRole('alert')).toHaveTextContent('4 of 134 songs were left out');
});

test('a second press while the first still works does nothing', async () => {
  const { backend, user } = show();
  await open(user, 'Music');
  await user.click(await screen.findByRole('button', { name: 'Playlists' }));
  const [more] = await screen.findAllByRole('button', { name: /^More for / });
  await user.click(more ?? expect.fail('no playlist'));
  const next = await screen.findByRole('button', { name: 'Play next' });
  const answer = Promise.withResolvers<null>();
  backend.stub('play_item', () => answer.promise);
  const pressed = () => sent(backend).filter(({ command }) => command === 'play_item').length;
  await user.dblClick(next);
  expect(pressed()).toBe(1);
  // Something else is another wish, and so is the same once it is done.
  await user.click(screen.getByRole('button', { name: 'Add to queue' }));
  expect(pressed()).toBe(2);
  answer.resolve(null);
  expect(await screen.findByText(/plays next|added to the queue/)).toBeInTheDocument();
  await user.click(next);
  expect(pressed()).toBe(3);
});

test('the last press wins, also when it was pressed before', async () => {
  const { backend, user } = show();
  await open(user, 'Queue');
  const answers: (() => void)[] = [];
  backend.stub('play_queue_position', () => {
    const answer = Promise.withResolvers<null>();
    answers.push(() => {
      answer.resolve(null);
    });
    return answer.promise;
  });
  const list = await screen.findByRole('list', { name: 'Queue' });
  const [first, second] = list.querySelectorAll('button.titles');
  if (!first || !second) throw new Error('no tracks');
  const asked = () =>
    sent(backend).flatMap(({ command, args }) =>
      command === 'play_queue_position' ? [(args as { index: number }).index] : [],
    );
  await user.click(first);
  await user.click(second);
  await user.dblClick(first);
  expect(asked()).toEqual([0, 1, 0]);
  // They take their time, and that is said until the last one is done.
  expect(await screen.findByText('Still working on it…', {}, { timeout: 3000 })).toBeInTheDocument();
  for (const answer of answers) answer();
  await waitFor(() => {
    expect(screen.queryByText('Still working on it…')).not.toBeInTheDocument();
  });
});

test('a removed favorite is gone at once, before the speakers answer', async () => {
  const { backend, user } = show();
  await open(user, 'Music');
  await user.click(await screen.findByRole('button', { name: 'More for Placeholder Radio' }));
  backend.stub('remove_favorite', () => new Promise<null>(() => {}));
  await user.click(screen.getByRole('button', { name: 'Remove from favorites' }));
  expect(screen.getByRole('list', { name: 'Favorites' })).not.toHaveTextContent('Placeholder Radio');
});

// No other kind of favorite is confirmed on real speakers yet.
test('a playlist can be added to favorites, and nothing else is offered', async () => {
  const { backend, user } = show();
  await open(user, 'Now playing');
  expect(await screen.findByRole('button', { name: 'Show queue' })).toBeInTheDocument();
  expect(screen.queryByRole('button', { name: 'Add to favorites' })).not.toBeInTheDocument();

  const more = async (list: string) => {
    const items = await screen.findByRole('list', { name: list });
    const [first] = within(items).getAllByRole('button', { name: /^More for / });
    if (!first) throw new Error(`nothing in ${list}`);
    await user.click(first);
    return within(items);
  };
  await open(user, 'Music');
  expect((await more('Favorites')).queryByRole('button', { name: 'Add to favorites' })).toBeNull();
  await user.click(screen.getByRole('button', { name: 'Radio' }));
  expect((await more('Radio stations')).queryByRole('button', { name: 'Add to favorites' })).toBeNull();

  await user.click(screen.getByRole('button', { name: 'Playlists' }));
  await user.click((await more('Playlists')).getByRole('button', { name: 'Add to favorites' }));
  expect(sent(backend).at(-1)?.command).toBe('add_favorite');
  expect(await screen.findByText(/added to favorites\.$/)).toBeInTheDocument();
});

test('turning the wheel while the page scrolls leaves the volume alone', async () => {
  const { backend } = show();
  const slider = await screen.findByRole('slider', { name: 'Volume, Workshop' });
  const content = screen.getByRole('main');

  fireEvent.scroll(content);
  const passedOn = fireEvent.wheel(slider, { deltaY: 100 });
  expect(passedOn, 'the page keeps scrolling').toBe(true);
  expect(sent(backend)).toEqual([]);

  // Once the page has come to rest, the wheel is for the volume again.
  await new Promise((resolve) => setTimeout(resolve, 500));
  expect(fireEvent.wheel(slider, { deltaY: 100 })).toBe(false);
  await waitFor(() => {
    expect(sent(backend).at(-1)).toEqual({
      command: 'adjust_room_volume',
      args: { room: 'workshop', delta: -2 },
    });
  });
});
