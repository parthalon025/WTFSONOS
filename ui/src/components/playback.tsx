// Art, transport buttons and volume, shared by every place that plays something.
import { useEffect, useState } from 'react';

import { type ArtId, type Group, type Room, type System, useBackend } from '../contract';
import { groupName, visibleGroups } from '../format';
import { useApp } from '../state';
import { IconButton, Select, Volume } from './controls';
import { Icon } from './Icon';

export function Art({ art, large }: { art: ArtId | null | undefined; large?: boolean }) {
  const backend = useBackend();
  const [broken, setBroken] = useState<ArtId | null>(null);
  const className = large ? 'art large' : 'art';
  if (!art || art === broken) {
    return (
      <span className={className} aria-hidden="true">
        <Icon name="music" />
      </span>
    );
  }
  return (
    <img
      className={className}
      src={backend.artUrl(art)}
      alt=""
      onError={() => {
        setBroken(art);
      }}
    />
  );
}

/** Chooses which group the window shows. It sits in the black bar. */
export function GroupPicker() {
  const { system, group, settings, selectRoom } = useApp();
  if (!system || !group) return null;
  const groups = visibleGroups(system, settings, group.coordinator);
  return (
    <Select
      className="room-picker"
      label="Room"
      hideLabel
      value={group.coordinator}
      options={groups.map((each) => [each.coordinator, groupName(each, system.rooms)] as const)}
      onChange={selectRoom}
    />
  );
}

export function RoomVolume({ room }: { room: Room }) {
  const { run, settings } = useApp();
  const step = settings?.volumeStep ?? 2;
  return (
    <Volume
      name={room.name}
      muted={room.muted}
      value={room.volume}
      disabled={room.fixedVolume || !room.reachable}
      step={step}
      wheelStep={step}
      onMute={(muted) => void run('set_room_mute', { room: room.id, muted })}
      onSet={(level) => run('set_room_volume', { room: room.id, level })}
      onStep={(delta) => run('adjust_room_volume', { room: room.id, delta })}
    />
  );
}

/** The volume of everything playing together. A group of one is its room. */
export function GroupVolume({ group, system }: { group: Group; system: System }) {
  const { run, settings } = useApp();
  const members = system.rooms.filter((room) => group.members.includes(room.id));
  const only = members.length === 1 ? members[0] : undefined;
  if (only) return <RoomVolume room={only} />;
  const step = settings?.volumeStep ?? 2;
  const room = group.coordinator;
  return (
    <Volume
      name={`group ${groupName(group, system.rooms)}`}
      muted={group.muted}
      value={group.volume}
      disabled={members.every((member) => member.fixedVolume)}
      step={step}
      wheelStep={step}
      onMute={(muted) => void run('set_group_mute', { room, muted })}
      onStart={() => void run('begin_group_volume', { room })}
      onSet={(level) => run('set_group_volume', { room, level })}
      onStep={(delta) => run('adjust_group_volume', { room, delta })}
    />
  );
}

/** Play or pause, for one group. Nothing when the source allows neither. */
export function PlayButton({ group, name, primary }: { group: Group; name: string; primary?: boolean }) {
  const { run } = useApp();
  const { state, actions } = group.playback;
  const playing = state === 'playing';
  const command = !playing ? 'play' : actions.pause ? 'pause' : 'stop';
  if (!actions[command]) return null;
  const label = { play: 'Play', pause: 'Pause', stop: 'Stop' }[command];
  return (
    <IconButton
      {...(primary ? { tone: 'primary' as const } : {})}
      label={`${label} ${name}`}
      icon={command}
      onClick={() => void run(command, { room: group.coordinator })}
    />
  );
}

/** The position of the playing track, counted on between two reads of the speaker. */
export function usePosition(group: Group | null): number | null {
  const position = group?.playback.positionSeconds ?? null;
  const playing = group?.playback.state === 'playing';
  const track = group?.playback.track?.title ?? '';
  const key = `${group?.id ?? ''}/${track}/${String(position)}`;
  const [ticked, setTicked] = useState({ key, seconds: 0 });

  useEffect(() => {
    if (!playing || position === null) return;
    const started = Date.now();
    const timer = setInterval(() => {
      setTicked({ key, seconds: Math.floor((Date.now() - started) / 1000) });
    }, 1000);
    return () => {
      clearInterval(timer);
    };
  }, [key, playing, position]);

  if (position === null) return null;
  const length = group?.playback.durationSeconds ?? Number.MAX_SAFE_INTEGER;
  return Math.min(length, position + (ticked.key === key ? ticked.seconds : 0));
}
