import { expect, test } from 'vitest';

import { BackendError, type System } from '../src/contract';
import { createMockBackend } from '../src/contract/mock';

const members = (system: System, room: string) =>
  system.groups.find((group) => group.members.includes(room))?.members;

test('grouping, moving music and leaving', async () => {
  const backend = createMockBackend();
  await backend.call('join_room', { room: 'greenhouse', with: 'workshop' });
  expect(members(await backend.call('get_system'), 'greenhouse')).toEqual(['workshop', 'greenhouse']);

  await backend.call('move_playback', { from: 'workshop', to: 'boathouse', keepSourceJoined: false });
  const system = await backend.call('get_system');
  expect(members(system, 'boathouse')).toEqual(['boathouse', 'greenhouse']);
  expect(members(system, 'workshop')).toEqual(['workshop']);
  expect((await backend.call('get_playback', { room: 'boathouse' })).track?.title).toBe('Track 2');

  await backend.call('ungroup_all');
  expect((await backend.call('get_system')).groups).toHaveLength(6);
});

test('a pair is one room until it is separated', async () => {
  const backend = createMockBackend();
  await backend.call('create_stereo_pair', { left: 'boathouse', right: 'lighthouse' });
  expect((await backend.call('get_system')).rooms.map((room) => room.id)).not.toContain('lighthouse');
  await backend.call('separate_stereo_pair', { room: 'boathouse' });
  const { rooms, groups } = await backend.call('get_system');
  expect(rooms).toHaveLength(6);
  expect(groups.flatMap((group) => group.members)).toHaveLength(6);
});

test('an edit of a list that changed is refused', async () => {
  const backend = createMockBackend();
  const { updateId } = await backend.call('get_queue', { room: 'workshop', offset: 0, limit: 5 });
  const edit = { room: 'workshop', start: 0, count: 2, insertBefore: 4, updateId };
  await backend.call('move_in_queue', edit);
  const { items } = await backend.call('get_queue', { room: 'workshop', offset: 0, limit: 5 });
  expect(items.map((item) => item.title)).toEqual(['Track 3', 'Track 4', 'Track 1', 'Track 2', 'Track 5']);
  await expect(backend.call('move_in_queue', edit)).rejects.toThrow('changed while you were editing');
});

test('playing a playlist replaces the queue', async () => {
  const backend = createMockBackend();
  await backend.call('play_item', { room: 'boathouse', item: 'SQ:1', mode: 'replace' });
  expect((await backend.call('get_queue', { room: 'boathouse', offset: 0, limit: 99 })).total).toBe(5);
  expect((await backend.call('get_playback', { room: 'boathouse' })).state).toBe('playing');
});

test('results are copies, and events carry the new state until listening stops', async () => {
  const backend = createMockBackend();
  const before = await backend.call('get_system');
  const seen: number[] = [];
  const stop = backend.on('system-changed', ({ rooms }) => {
    seen.push(rooms.find((room) => room.id === 'workshop')?.volume ?? -1);
  });
  await backend.call('set_room_volume', { room: 'workshop', level: 41 });
  stop();
  await backend.call('set_room_volume', { room: 'workshop', level: 42 });
  expect(seen).toEqual([41]);
  expect(before.rooms.find((room) => room.id === 'workshop')?.volume).toBe(20);
});

test('failures can be switched on and off', async () => {
  const backend = createMockBackend();
  backend.fail('play', { kind: 'unreachable', message: 'No answer.', nextStep: 'Check the power.' });
  await expect(backend.call('play', { room: 'workshop' })).rejects.toBeInstanceOf(BackendError);
  backend.heal('play');
  await expect(backend.call('play', { room: 'workshop' })).resolves.toBeNull();
});
