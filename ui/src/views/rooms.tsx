// Rooms and groups: what plays where, how loud, and who plays together.
import { useState } from 'react';

import { Button, Check, IconButton, Select, Slider, TextField } from '../components/controls';
import { Confirm } from '../components/feedback';
import { Icon } from '../components/Icon';
import { GroupVolume, PlayButton, RoomVolume } from '../components/playback';
import { type Group, type Preset, type Room, type RoomId, type System, useBackend } from '../contract';
import { bondedNote, groupName, roomName, sortRooms, sourceLabel, visibleGroups } from '../format';
import { useApp, useLoad } from '../state';

function summary(group: Group, system: System): string {
  const { state, track, source } = group.playback;
  if (source.kind === 'none') return 'Nothing playing';
  const what = track?.title ?? sourceLabel(source, system.rooms);
  const word = { playing: 'Playing', paused: 'Paused', stopped: 'Stopped', transitioning: 'Starting' }[state];
  return `${word}: ${what}`;
}

function RoomTags({ room }: { room: Room }) {
  const note = bondedNote(room);
  return (
    <>
      {note && <span className="tag">{note}</span>}
      {room.battery && (
        <span className="tag" title={room.battery.charging ? 'Charging' : 'On battery'}>
          <span className="visually-hidden">Battery </span>
          {room.battery.percent}%{room.battery.charging ? ' charging' : ''}
        </span>
      )}
      {!room.reachable && <span className="tag accent">Offline</span>}
    </>
  );
}

function Member({ room, group }: { room: Room; group: Group }) {
  const { run } = useApp();
  const locked = room.lockedVolume !== null;
  return (
    <li className="setting">
      <div className="row">
        <h4 className="row grow small">
          <span>{room.name}</span>
          <RoomTags room={room} />
        </h4>
        <IconButton
          label={`Hold ${room.name} at this volume`}
          icon={locked ? 'lock' : 'unlock'}
          aria-pressed={locked}
          onClick={() => void run('lock_room_volume', { room: room.id, level: locked ? null : room.volume })}
        />
        {group.members.length > 1 && (
          <IconButton
            label={`Remove ${room.name} from the group`}
            icon="close"
            onClick={() => void run('leave_group', { room: room.id })}
          />
        )}
      </div>
      <RoomVolume room={room} />
    </li>
  );
}

/** Tick the rooms that should play together. */
function GroupEditor({ group, system, close }: { group: Group; system: System; close: () => void }) {
  const { run, say, settings } = useApp();
  const [members, setMembers] = useState<RoomId[]>(group.members);
  const rooms = sortRooms(system.rooms, settings);
  return (
    <form
      className="stack"
      onSubmit={(event) => {
        event.preventDefault();
        void run('set_group_members', { coordinator: group.coordinator, members }).then((done) => {
          if (done) close();
        });
      }}
    >
      <fieldset className="checks">
        <legend>Rooms playing together</legend>
        <div className="grid">
          {rooms.map((room) => (
            <Check
              key={room.id}
              label={room.name}
              checked={members.includes(room.id)}
              // The leading room holds the music, so it cannot be ticked out.
              disabled={room.id === group.coordinator}
              onChange={(checked) => {
                setMembers(checked ? [...members, room.id] : members.filter((member) => member !== room.id));
              }}
            />
          ))}
        </div>
      </fieldset>
      <div className="row end">
        {group.members.length > 1 && (
          <Button
            onClick={() =>
              void run('level_group', { room: group.coordinator, level: group.volume }).then((done) => {
                if (done) say(`Every room in the group is at ${group.volume}.`);
              })
            }
          >
            Level volumes
          </Button>
        )}
        <Button type="submit" tone="primary">
          Apply
        </Button>
      </div>
    </form>
  );
}

function MoveMusic({ group, system, close }: { group: Group; system: System; close: () => void }) {
  const { run } = useApp();
  const targets = system.rooms.filter((room) => room.id !== group.coordinator);
  const [to, setTo] = useState<RoomId>(targets[0]?.id ?? '');
  const [keep, setKeep] = useState(false);
  return (
    <form
      className="stack"
      onSubmit={(event) => {
        event.preventDefault();
        const args = { from: group.coordinator, to, keepSourceJoined: keep };
        void run('move_playback', args).then((done) => {
          if (done) close();
        });
      }}
    >
      <Select
        label="Move music to"
        value={to}
        options={targets.map((room) => [room.id, room.name] as const)}
        onChange={setTo}
      />
      <Check
        label={`Keep ${roomName(system.rooms, group.coordinator)} playing too`}
        checked={keep}
        onChange={setKeep}
      />
      <div className="row end">
        <Button type="submit">Move</Button>
      </div>
    </form>
  );
}

/** A saved group is a preset that only holds rooms and their volumes. */
function SaveGroup({ group, system }: { group: Group; system: System }) {
  const { run, say } = useApp();
  const [name, setName] = useState('');
  return (
    <form
      className="row end"
      onSubmit={(event) => {
        event.preventDefault();
        const rooms = group.members.map((room) => ({
          room,
          volume: system.rooms.find((each) => each.id === room)?.volume ?? null,
          sound: [],
        }));
        const preset = { name: name.trim(), rooms, item: null };
        void run('save_preset', { id: null, preset }).then((done) => {
          if (!done) return;
          say(`Saved ${done.value.name}.`);
          setName('');
        });
      }}
    >
      <TextField label="Save this group as" value={name} onChange={setName} maxLength={60} />
      <Button type="submit">Save group</Button>
    </form>
  );
}

function GroupCard({ group, system }: { group: Group; system: System }) {
  const { room: chosen, selectRoom } = useApp();
  const [editing, setEditing] = useState(false);
  const name = groupName(group, system.rooms);
  const members = group.members
    .map((id) => system.rooms.find((room) => room.id === id))
    .filter((room) => room !== undefined);
  const solo = members.length === 1 ? members[0] : undefined;
  const selected = chosen !== null && group.members.includes(chosen.id);
  const playing = group.playback.state === 'playing';

  return (
    <li className={selected ? 'card selected' : 'card'}>
      <div className="item">
        <h3 className="titles">
          <button
            type="button"
            className="titles"
            aria-pressed={selected}
            onClick={() => {
              selectRoom(group.coordinator);
            }}
          >
            <span className="title">{name}</span>
            <span className="sub status">
              {playing && <span className="dot" aria-hidden="true" />}
              {summary(group, system)}
            </span>
          </button>
        </h3>
        <PlayButton group={group} name={name} />
        <IconButton
          label={`Group ${name}`}
          icon={editing ? 'up' : 'rooms'}
          aria-expanded={editing}
          onClick={() => {
            setEditing(!editing);
          }}
        />
      </div>
      {solo ? (
        <>
          {(bondedNote(solo) !== null || solo.battery !== null || !solo.reachable) && (
            <p className="row">
              <RoomTags room={solo} />
            </p>
          )}
          <RoomVolume room={solo} />
        </>
      ) : (
        <>
          <div className="setting">
            <span className="label" aria-hidden="true">
              Group volume
            </span>
            <GroupVolume group={group} system={system} />
          </div>
          <ul className="panel" aria-label={`Rooms in ${name}`}>
            {members.map((room) => (
              <Member key={room.id} room={room} group={group} />
            ))}
          </ul>
        </>
      )}
      {editing && (
        <div className="panel">
          <GroupEditor
            key={`rooms/${group.members.join()}`}
            group={group}
            system={system}
            close={() => {
              setEditing(false);
            }}
          />
          {group.playback.source.kind !== 'none' && system.rooms.length > 1 && (
            <MoveMusic
              key={`move/${group.coordinator}`}
              group={group}
              system={system}
              close={() => {
                setEditing(false);
              }}
            />
          )}
          <SaveGroup group={group} system={system} />
        </div>
      )}
    </li>
  );
}

function SavedGroups({ system }: { system: System }) {
  const backend = useBackend();
  const { run, say } = useApp();
  const presets = useLoad('presets', () => backend.call('list_presets'), ['presets']);
  const [deleting, setDeleting] = useState<Preset | null>(null);
  const saved = presets.data?.filter((preset) => preset.item === null) ?? [];
  if (saved.length === 0) return null;
  const rooms = (preset: Preset) =>
    preset.rooms.map((entry) => roomName(system.rooms, entry.room)).join(' + ');
  return (
    <section className="section" aria-label="Saved groups">
      <h3>Saved groups</h3>
      <ul className="list">
        {saved.map((preset) => (
          <li key={preset.id} className="item">
            <span className="titles">
              <span className="title">{preset.name}</span>
              <span className="sub">{rooms(preset)}</span>
            </span>
            <Button
              aria-label={`Use ${preset.name}`}
              onClick={() =>
                void run('apply_preset', { id: preset.id }).then((done) => {
                  if (done) say(`${preset.name} is set.`);
                })
              }
            >
              Use
            </Button>
            <IconButton
              label={`Delete ${preset.name}`}
              icon="trash"
              onClick={() => {
                setDeleting(preset);
              }}
            />
          </li>
        ))}
      </ul>
      {deleting && (
        <Confirm
          title={`Delete ${deleting.name}?`}
          action="Delete"
          onClose={() => {
            setDeleting(null);
          }}
          onConfirm={() => void run('delete_preset', { id: deleting.id })}
        >
          <p>The saved group is removed from this PC. The rooms stay as they are.</p>
        </Confirm>
      )}
    </section>
  );
}

/** A short message in chosen rooms. They return to what they were playing. */
function Announce({ system }: { system: System }) {
  const { run, say, settings } = useApp();
  const [open, setOpen] = useState(false);
  const [rooms, setRooms] = useState<RoomId[]>([]);
  const [text, setText] = useState('');
  const [volume, setVolume] = useState(25);
  return (
    <section className="section" aria-label="Announce">
      <div className="row">
        <h3 className="grow">Announce</h3>
        <Button
          aria-expanded={open}
          onClick={() => {
            setOpen(!open);
          }}
        >
          {open ? 'Close' : 'New announcement'}
        </Button>
      </div>
      {open && (
        <form
          className="stack"
          onSubmit={(event) => {
            event.preventDefault();
            const announcement = text.trim()
              ? { kind: 'text' as const, text: text.trim() }
              : { kind: 'chime' as const };
            void run('announce', { rooms, announcement, volume }).then((done) => {
              if (done) say('Announcement sent.');
            });
          }}
        >
          <fieldset className="checks">
            <legend>Rooms</legend>
            <div className="grid">
              {sortRooms(system.rooms, settings).map((room) => (
                <Check
                  key={room.id}
                  label={room.name}
                  checked={rooms.includes(room.id)}
                  onChange={(checked) => {
                    setRooms(checked ? [...rooms, room.id] : rooms.filter((id) => id !== room.id));
                  }}
                />
              ))}
            </div>
          </fieldset>
          <TextField
            label="Message (empty plays a chime)"
            value={text}
            onChange={setText}
            required={false}
            maxLength={200}
          />
          <div className="setting">
            <span className="label" aria-hidden="true">
              Volume
            </span>
            <Slider
              label="Announcement volume"
              value={volume}
              onSet={(level) => {
                setVolume(level);
                return Promise.resolve(level);
              }}
            />
          </div>
          <p className="muted small">
            A message is played over the music, which then goes on. Windows may ask to let WTFSONOS on your
            network, so that the speaker can fetch it. If you say no, everything else still works.
          </p>
          <div className="row end">
            <Button type="submit" tone="primary" disabled={rooms.length === 0}>
              Announce
            </Button>
          </div>
        </form>
      )}
    </section>
  );
}

export function Rooms({ system }: { system: System }) {
  const { run, room, settings } = useApp();
  const hidden = settings?.hiddenRooms ?? [];
  const groups = visibleGroups(system, settings);
  const grouped = system.groups.some((group) => group.members.length > 1);

  return (
    <div className="page">
      <div className="row">
        <h2 className="grow">Rooms</h2>
        {room && system.groups.length > 1 && (
          <Button icon="plus" onClick={() => void run('group_all', { coordinator: room.id })}>
            Group all
          </Button>
        )}
        {grouped && <Button onClick={() => void run('ungroup_all')}>Ungroup all</Button>}
      </div>
      <ul className="stack">
        {groups.map((group) => (
          <GroupCard key={group.coordinator} group={group} system={system} />
        ))}
      </ul>
      {hidden.length > 0 && (
        <p className="muted small status">
          <Icon name="rooms" />
          Some rooms are hidden. Change this in Settings, Rooms.
        </p>
      )}
      <SavedGroups system={system} />
      <Announce system={system} />
    </div>
  );
}
