// Sound, alarms, presets, PC sound and settings.
import { act, screen, waitFor, within } from '@testing-library/react';
import { expect, test } from 'vitest';

import { createMockBackend } from '../src/contract/mock';
import { accelerator } from '../src/views/hotkeys';
import { open, sent, show } from './show';

const tab = (name: string) =>
  within(screen.getByRole('navigation', { name: 'Settings sections' })).getByRole('button', { name });

test('sound shows only what the room supports', async () => {
  const { backend, user } = show();
  await open(user, 'Sound');
  expect(await screen.findByRole('slider', { name: 'Bass' })).toBeInTheDocument();
  expect(screen.queryByRole('switch', { name: 'Night Sound' })).not.toBeInTheDocument();
  expect(screen.queryByRole('switch', { name: 'Sub' })).not.toBeInTheDocument();

  await user.selectOptions(screen.getByRole('combobox', { name: 'Sound settings for' }), 'Cinema');
  await user.click(await screen.findByRole('switch', { name: 'Night Sound' }));
  expect(sent(backend).at(-1)).toEqual({
    command: 'set_sound',
    args: { room: 'cinema', change: { setting: 'nightSound', value: true } },
  });
  expect(screen.queryByRole('slider', { name: 'Balance' })).not.toBeInTheDocument();
  await user.click(screen.getByRole('radio', { name: 'Max' }));
  expect(sent(backend).at(-1)?.args).toMatchObject({ change: { setting: 'speechEnhancement', value: 4 } });
});

test('a fixed line-out asks first', async () => {
  const { backend, user } = show();
  await open(user, 'Sound');
  await user.click(await screen.findByRole('switch', { name: 'Fixed line-out level' }));
  expect(sent(backend)).toEqual([]);
  await user.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Fix level' }));
  expect(sent(backend).at(-1)?.args).toMatchObject({ change: { setting: 'outputFixed', value: true } });
});

test('an alarm is made for chosen days, switched off and deleted', async () => {
  const { backend, user } = show();
  await open(user, 'Alarms');
  await user.click(screen.getByRole('button', { name: 'New alarm' }));
  const form = within(screen.getByRole('form', { name: 'Alarm' }));
  await user.selectOptions(form.getByRole('combobox', { name: 'Repeat' }), 'Chosen days');
  await user.click(form.getByRole('checkbox', { name: 'Saturday' }));
  await user.selectOptions(form.getByRole('combobox', { name: 'Sound' }), 'Placeholder Radio');
  await user.selectOptions(form.getByRole('combobox', { name: 'When it ends' }), 'Start again');
  expect(form.getByRole('option', { name: 'Example FM' })).toBeInTheDocument();
  await user.click(form.getByRole('button', { name: 'Save alarm' }));
  expect(sent(backend).at(-1)).toMatchObject({
    command: 'create_alarm',
    args: {
      alarm: {
        room: 'workshop',
        time: '07:00',
        recurrence: { kind: 'days', days: [1, 6] },
        item: 'FV:2/1',
        repeat: 'all',
      },
    },
  });

  const list = await screen.findByRole('list', { name: 'Alarms' });
  expect(list).toHaveTextContent('Mon, Sat');
  await user.click(screen.getByRole('switch', { name: '07:00 alarm in Workshop' }));
  expect(sent(backend).at(-1)).toMatchObject({ command: 'set_alarm_enabled', args: { enabled: false } });
  await user.click(screen.getByRole('button', { name: 'Delete 07:30 alarm in Greenhouse' }));
  await user.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Delete' }));
  await waitFor(() => {
    expect(screen.queryByText('07:30')).not.toBeInTheDocument();
  });

  await user.click(screen.getByRole('button', { name: 'Edit 07:00 alarm in Workshop' }));
  await user.click(screen.getByRole('button', { name: 'Save alarm' }));
  const update = sent(backend).at(-1);
  expect(update?.command).toBe('update_alarm');
  expect(update?.args).not.toHaveProperty('alarm.soundTitle');
});

test('editing starts in the form and ends at the button that opened it', async () => {
  const { user } = show();
  await open(user, 'Alarms');
  const edit = await screen.findByRole('button', { name: 'Edit 07:30 alarm in Greenhouse' });
  await user.click(edit);
  expect(screen.getByLabelText('Time')).toHaveFocus();
  await user.click(screen.getByRole('button', { name: 'Cancel' }));
  expect(edit).toHaveFocus();
  await user.click(edit);
  await user.click(screen.getByRole('button', { name: 'Save alarm' }));
  await waitFor(() => {
    expect(screen.queryByRole('form', { name: 'Alarm' })).not.toBeInTheDocument();
  });
  expect(screen.getByRole('button', { name: 'Edit 07:30 alarm in Greenhouse' })).toHaveFocus();

  // From one row to another, without closing the form in between.
  await open(user, 'Presets');
  await user.click(await screen.findByRole('button', { name: 'New preset' }));
  const name = await screen.findByRole('textbox', { name: 'Preset name' });
  expect(name).toHaveFocus();
  const evening = screen.getByRole('button', { name: 'Edit Evening' });
  await user.click(evening);
  expect(screen.getByRole('textbox', { name: 'Preset name' })).toHaveValue('Evening');
  expect(screen.getByRole('textbox', { name: 'Preset name' })).toHaveFocus();
  // Every room has its own, so each says which.
  expect(screen.getByRole('checkbox', { name: 'Set volume, Workshop' })).toBeChecked();
  expect(screen.getByRole('checkbox', { name: 'Set volume, Greenhouse' })).toBeChecked();
  await user.click(screen.getByRole('button', { name: 'Cancel' }));
  expect(evening).toHaveFocus();
});

test('a preset starts from the room and is applied', async () => {
  const { backend, user } = show();
  await open(user, 'Presets');
  await user.click(screen.getByRole('button', { name: 'New preset' }));
  const form = within(await screen.findByRole('form', { name: 'Preset' }));
  await user.type(form.getByRole('textbox', { name: 'Preset name' }), 'Work');
  await user.click(form.getByRole('checkbox', { name: 'Boathouse' }));
  await user.selectOptions(form.getByRole('combobox', { name: 'Play' }), 'Morning');
  await user.click(form.getByRole('button', { name: 'Save preset' }));
  expect(sent(backend).at(-1)).toMatchObject({
    command: 'save_preset',
    args: {
      id: null,
      preset: { name: 'Work', rooms: [{ room: 'workshop' }, { room: 'boathouse' }], item: { id: 'SQ:1' } },
    },
  });
  await user.click(await screen.findByRole('button', { name: 'Start Work' }));
  expect(await screen.findByText('Work is set.')).toBeInTheDocument();
});

test('a preset without a name is refused when it is saved, as in the real app', async () => {
  const backend = createMockBackend();
  const preset = await backend.call('capture_preset', { room: 'workshop', name: '' });
  await expect(backend.call('save_preset', { id: null, preset })).rejects.toThrow('Give it a name.');
});

test('PC sound ties an output to a room without renaming it unless asked', async () => {
  const { backend, user } = show();
  await open(user, 'PC sound');
  expect(await screen.findByText(/a few seconds late/)).toBeInTheDocument();
  expect(await screen.findByRole('combobox', { name: 'Windows output' })).toHaveValue('digital');
  await user.click(screen.getByRole('button', { name: 'Use this output' }));
  expect(sent(backend).at(-1)).toEqual({
    command: 'set_pc_audio_route',
    args: { route: { output: 'digital', room: 'workshop', renameOutput: false, onlyThisRoom: false } },
  });
  expect(await screen.findByText('Ready: waiting for sound')).toBeInTheDocument();

  await user.click(screen.getByRole('button', { name: 'Send to Workshop' }));
  expect(await screen.findByText('Playing on Workshop')).toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: 'Stop' }));
  await user.click(screen.getByRole('button', { name: 'Turn off' }));
  expect(sent(backend).at(-1)).toEqual({ command: 'set_pc_audio_route', args: { route: null } });
});

test('PC sound names the rooms that would play it, and can take one room alone', async () => {
  const backend = createMockBackend();
  await backend.call('join_room', { room: 'greenhouse', with: 'workshop' });
  const { user } = show('main', backend);
  await open(user, 'PC sound');
  const now = within(await screen.findByRole('region', { name: 'Send now' }));
  expect(now.getByText('Plays in every room of the group: Workshop + Greenhouse.')).toBeInTheDocument();
  const route = within(screen.getByRole('form', { name: 'As a Windows output' }));
  expect(route.getByText(/Workshop \+ Greenhouse/)).toBeInTheDocument();
  expect(screen.getByText('PC sound is off')).toBeInTheDocument();

  await user.click(now.getByRole('checkbox', { name: /^Only in Workshop/ }));
  await user.click(now.getByRole('button', { name: 'Send to Workshop' }));
  expect(sent(backend).at(-1)).toEqual({
    command: 'send_pc_sound',
    args: { room: 'workshop', onlyThisRoom: true },
  });
  expect(await screen.findByText('Playing on Workshop')).toBeInTheDocument();
});

test('the theme is applied, and everything that touches Windows starts off', async () => {
  const { user } = show();
  await open(user, 'Settings');
  expect(await screen.findByRole('switch', { name: 'Start WTFSONOS when you sign in' })).not.toBeChecked();
  expect(screen.getByRole('switch', { name: /media keys/ })).not.toBeChecked();
  await user.click(screen.getByRole('radio', { name: 'Dark' }));
  await waitFor(() => {
    expect(document.documentElement).toHaveAttribute('data-theme', 'dark');
  });
  await user.click(screen.getByRole('radio', { name: 'Same as Windows' }));
  await waitFor(() => {
    expect(document.documentElement).not.toHaveAttribute('data-theme');
  });
});

test('automatic updates are on, say what they wait for and can be switched off', async () => {
  const { backend, user } = show();
  await open(user, 'Settings');
  const updates = within(await screen.findByRole('region', { name: 'Updates' }));
  const status = await updates.findByRole('status');
  await waitFor(() => {
    expect(status).toHaveTextContent('You have the newest version.');
  });
  act(() => {
    backend.emit('update-changed', { state: { kind: 'waiting', version: '0.2.0' }, problem: null });
  });
  expect(status).toHaveTextContent(/Version 0\.2\.0 installs itself when WTFSONOS is idle/);
  expect(updates.queryByRole('button')).not.toBeInTheDocument();

  const automatic = updates.getByRole('switch', { name: 'Update WTFSONOS automatically' });
  expect(automatic).toBeChecked();
  await user.click(automatic);
  expect(sent(backend).at(-1)?.args).toEqual({ change: { setting: 'automaticUpdates', value: false } });
  await waitFor(() => {
    expect(status).toHaveTextContent('WTFSONOS does not look for new versions.');
  });
});

test('a version that does not install itself is told, with the reason and the page', async () => {
  const backend = createMockBackend();
  const problem = 'Version 0.2.0 did not work on this PC, so version 0.1.0 is back.';
  backend.stub('get_update_status', () => ({ state: { kind: 'available', version: '0.2.0' }, problem }));
  const { user } = show('main', backend);
  await open(user, 'Settings');
  expect(await screen.findByText(problem)).toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: 'Open the download page' }));
  expect(sent(backend).at(-1)?.args).toEqual({ page: 'newestRelease' });
});

test('rooms are pinned, hidden, renamed and bonded after a question', async () => {
  const { backend, user } = show();
  await open(user, 'Settings');
  await user.click(tab('Rooms'));
  await user.click(await screen.findByRole('button', { name: 'Pin Workshop' }));
  await user.click(screen.getByRole('button', { name: 'Hide Lighthouse' }));
  const first = within(screen.getByRole('list', { name: 'Rooms' })).getAllByRole('listitem')[0];
  expect(first).toHaveTextContent('Workshop');

  await user.click(screen.getByRole('button', { name: 'Set up Boathouse' }));
  await user.selectOptions(
    await screen.findByRole('combobox', { name: 'Stereo pair: right speaker' }),
    'Lighthouse',
  );
  await user.click(screen.getByRole('button', { name: 'Make pair' }));
  expect(sent(backend).map(({ command }) => command)).not.toContain('create_stereo_pair');
  await user.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Make pair' }));
  expect(sent(backend)).toContainEqual({
    command: 'create_stereo_pair',
    args: { left: 'boathouse', right: 'lighthouse' },
  });

  const name = screen.getByRole('textbox', { name: 'Room name' });
  await user.clear(name);
  await user.type(name, 'Jetty');
  await user.click(screen.getByRole('button', { name: 'Rename' }));
  expect(await screen.findByRole('button', { name: 'Set up Jetty' })).toBeInTheDocument();
});

test('line-in, autoplay, lights and details are set per room', async () => {
  const { backend, user } = show();
  await open(user, 'Settings');
  await user.click(tab('Rooms'));
  await user.click(await screen.findByRole('button', { name: 'Set up Workshop' }));
  const name = await screen.findByRole('textbox', { name: 'Line-in name' });
  await user.clear(name);
  await user.type(name, 'Deck');
  await user.click(screen.getByRole('button', { name: 'Save line-in' }));
  expect(sent(backend).at(-1)).toEqual({
    command: 'set_line_in',
    args: { room: 'workshop', name: 'Deck', level: 5 },
  });
  await user.selectOptions(
    screen.getByRole('combobox', { name: 'When line-in starts, play in' }),
    'Boathouse',
  );
  expect(sent(backend).at(-1)).toMatchObject({ command: 'set_autoplay', args: { source: 'lineIn' } });
  await user.click(screen.getByRole('switch', { name: 'Status light' }));
  expect(sent(backend).at(-1)).toMatchObject({ command: 'set_device_control' });
  await user.click(screen.getByRole('button', { name: 'Show details' }));
  expect(await screen.findByText('FAKE')).toBeInTheDocument();
});

test('a hotkey is recorded from the keyboard and cleared', async () => {
  const { backend, user } = show();
  await open(user, 'Settings');
  await user.click(tab('Hotkeys'));
  await user.click(await screen.findByRole('button', { name: 'Set keys for Play or pause' }));
  await user.keyboard('{Control>}{Alt>}[Space]{/Alt}{/Control}');
  expect(sent(backend).at(-1)).toEqual({
    command: 'change_setting',
    args: { change: { setting: 'hotkeys', value: [{ action: 'playPause', keys: 'Ctrl+Alt+Space' }] } },
  });
  expect(await screen.findByText('Ctrl+Alt+Space')).toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: 'Clear keys for Play or pause' }));
  expect(sent(backend).at(-1)?.args).toEqual({ change: { setting: 'hotkeys', value: [] } });
});

test('a hotkey needs a modifier, so that typing is never taken over', () => {
  const press = (code: string, held: Partial<Record<'ctrlKey' | 'altKey' | 'shiftKey' | 'metaKey', true>>) =>
    accelerator({ code, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, ...held });
  expect(press('KeyK', {})).toBeNull();
  expect(press('KeyK', { shiftKey: true })).toBeNull();
  expect(press('ControlLeft', { ctrlKey: true })).toBeNull();
  expect(press('KeyK', { ctrlKey: true, shiftKey: true })).toBe('Ctrl+Shift+K');
  expect(press('ArrowUp', { metaKey: true })).toBe('Super+Up');
  expect(press('F9', {})).toBe('F9');
});

test('an assistant is connected only after its change is shown', async () => {
  const { backend, user } = show();
  await open(user, 'Settings');
  await user.click(tab('Assistants'));
  await user.click(await screen.findByRole('button', { name: 'Connect Claude Code to WTFSONOS' }));
  const dialog = within(await screen.findByRole('dialog', { name: 'Connect Claude Code to WTFSONOS?' }));
  expect(dialog.getByRole('region', { name: 'Added to mcpServers' })).toHaveTextContent('wtfsonos');
  expect(sent(backend).map(({ command }) => command)).not.toContain('apply_mcp_client_change');
  await user.click(dialog.getByRole('button', { name: 'Make this change' }));
  expect(
    await screen.findByRole('button', { name: 'Disconnect Claude Code from WTFSONOS' }),
  ).toBeInTheDocument();
  expect(screen.queryByRole('button', { name: /Cursor/ })).not.toBeInTheDocument();
  expect(screen.getByRole('slider', { name: 'Loudest volume an assistant can set' })).toHaveValue('60');
});

test('Sonos 27mcp is connected on its own, after its three facts are shown', async () => {
  const { backend, user } = show();
  await open(user, 'Settings');
  await user.click(tab('Assistants'));
  await user.click(await screen.findByRole('button', { name: 'Connect Claude Code to Sonos 27mcp' }));
  const dialog = within(await screen.findByRole('dialog'));
  for (const fact of [
    /needs a Sonos sign-in/,
    /goes through the Sonos cloud/,
    /not follow the volume limit/,
  ]) {
    expect(dialog.getByText(fact)).toBeInTheDocument();
  }
  await user.click(dialog.getByRole('button', { name: 'Make this change' }));
  expect(
    await screen.findByRole('button', { name: 'Disconnect Claude Code from Sonos 27mcp' }),
  ).toBeInTheDocument();
  expect(screen.getByRole('button', { name: 'Connect Claude Code to WTFSONOS' })).toBeInTheDocument();
  expect(sent(backend).at(-1)?.args).toMatchObject({ server: 'sonos', connect: true });

  // Claude Desktop keeps it in the account, so there are steps instead of a button.
  await user.click(screen.getByRole('button', { name: 'Open connectors for Claude Desktop' }));
  expect(sent(backend).at(-1)?.args).toEqual({ page: 'claudeConnectors' });
});

test('damaged data can be repaired from the diagnostics, after a question', async () => {
  const backend = createMockBackend();
  const healthy = await backend.call('get_diagnostics');
  backend.stub('get_diagnostics', () => ({ ...healthy, repairable: true }));
  const { user } = show('main', backend);
  await open(user, 'Settings');
  await user.click(tab('Diagnostics'));
  expect(await screen.findByRole('region', { name: 'Recent problems' })).toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: 'Repair saved data' }));
  expect(sent(backend)).toEqual([]);
  backend.stub('get_diagnostics', () => healthy);
  await user.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Repair' }));
  expect(sent(backend).at(-1)?.command).toBe('repair_saved_data');
  await waitFor(() => {
    expect(screen.queryByRole('button', { name: 'Repair saved data' })).not.toBeInTheDocument();
  });
});

test('about and diagnostics', async () => {
  const { user } = show();
  await open(user, 'Settings');
  await user.click(tab('About'));
  expect(await screen.findByText('0.1.0')).toBeInTheDocument();
  expect(screen.getByRole('region', { name: 'Geist license' })).toHaveTextContent('SIL Open Font License');
  await user.click(tab('Diagnostics'));
  await user.click(await screen.findByRole('button', { name: 'Copy report' }));
  expect(await screen.findByText('Report copied.')).toBeInTheDocument();
  await expect(navigator.clipboard.readText()).resolves.toContain('WTFSONOS 0.1.0');
});
