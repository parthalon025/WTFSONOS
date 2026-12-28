// Rooms in the settings: their order, and setting each one up.
import { type ReactNode, useState } from 'react';

import { Button, IconButton, Select, Setting, Switch, TextField } from '../components/controls';
import { Confirm, Empty, Loaded } from '../components/feedback';
import {
  type Autoplay,
  type AutoplaySource,
  type DeviceControlChange,
  type DeviceDetails,
  type LineIn,
  type PlayerRole,
  type Room,
  type RoomId,
  type Settings,
  type System,
  useBackend,
} from '../contract';
import { bondedNote, roomName, sortRooms } from '../format';
import { useApp, useLoad } from '../state';
import { AddSpeaker } from './status';

interface Question {
  title: string;
  text: string;
  action: string;
  confirm: () => void;
}

/** Stereo pairs, surrounds and subs. Each change asks first. */
function Bonding({ room, system }: { room: Room; system: System }) {
  const backend = useBackend();
  const { run, say, refresh } = useApp();
  const options = useLoad(`bonding/${room.id}/${room.players.map((player) => player.id).join()}`, () =>
    backend.call('get_bonding_options', { room: room.id }),
  );
  const [question, setQuestion] = useState<Question | null>(null);
  const [partner, setPartner] = useState('');
  const [left, setLeft] = useState('');
  const [right, setRight] = useState('');
  const [sub, setSub] = useState('');

  const done = (result: unknown, words: string) => {
    if (!result) return;
    say(words);
    void refresh();
  };
  const name = (id: RoomId) => roomName(system.rooms, id);
  const choices = (ids: RoomId[]) => [
    ['', 'Choose a room'] as const,
    ...ids.map((id) => [id, name(id)] as const),
  ];

  return (
    <Loaded {...options}>
      {(can) => (
        <div className="stack">
          {can.pairWith.length === 0 &&
            can.surrounds.length < 2 &&
            can.subs.length === 0 &&
            can.removableSubs.length === 0 &&
            !can.canSeparatePair &&
            !can.canRemoveSurrounds && <Empty>No speaker can be bonded to this room.</Empty>}
          {can.pairWith.length > 0 && (
            <div className="row end">
              <Select
                label="Stereo pair: right speaker"
                value={partner}
                options={choices(can.pairWith)}
                onChange={setPartner}
              />
              <Button
                disabled={!partner}
                onClick={() => {
                  setQuestion({
                    title: 'Make a stereo pair?',
                    text: `${room.name} becomes the left speaker and ${name(partner)} the right one. ${name(partner)} is no longer a room of its own.`,
                    action: 'Make pair',
                    confirm: () =>
                      void run('create_stereo_pair', { left: room.id, right: partner }).then((result) => {
                        done(result, 'Stereo pair made.');
                      }),
                  });
                }}
              >
                Make pair
              </Button>
            </div>
          )}
          {can.surrounds.length > 1 && (
            <div className="row end">
              <Select
                label="Left surround"
                value={left}
                options={choices(can.surrounds)}
                onChange={setLeft}
              />
              <Select
                label="Right surround"
                value={right}
                options={choices(can.surrounds)}
                onChange={setRight}
              />
              <Button
                disabled={!left || !right || left === right}
                onClick={() => {
                  setQuestion({
                    title: 'Add surrounds?',
                    text: `${name(left)} and ${name(right)} become the rear speakers of ${room.name}.`,
                    action: 'Add surrounds',
                    confirm: () =>
                      void run('add_surrounds', { room: room.id, left, right }).then((result) => {
                        done(result, 'Surrounds added.');
                      }),
                  });
                }}
              >
                Add surrounds
              </Button>
            </div>
          )}
          {can.subs.length > 0 && (
            <div className="row end">
              <Select
                label="Sub"
                value={sub}
                options={[['', 'Choose a sub'], ...can.subs.map((each) => [each.id, each.model] as const)]}
                onChange={setSub}
              />
              <Button
                disabled={!sub}
                onClick={() => {
                  setQuestion({
                    title: 'Add the Sub?',
                    text: `It plays the low notes of ${room.name}.`,
                    action: 'Add Sub',
                    confirm: () =>
                      void run('add_sub', { room: room.id, sub }).then((result) => {
                        done(result, 'Sub added.');
                      }),
                  });
                }}
              >
                Add Sub
              </Button>
            </div>
          )}
          <div className="row">
            {can.canSeparatePair && (
              <Button
                onClick={() => {
                  setQuestion({
                    title: 'Separate the stereo pair?',
                    text: `${room.name} becomes two rooms again.`,
                    action: 'Separate',
                    confirm: () =>
                      void run('separate_stereo_pair', { room: room.id }).then((result) => {
                        done(result, 'Stereo pair separated.');
                      }),
                  });
                }}
              >
                Separate stereo pair
              </Button>
            )}
            {can.canRemoveSurrounds && (
              <Button
                onClick={() => {
                  setQuestion({
                    title: 'Remove the surrounds?',
                    text: `Both become rooms of their own. This resets the Trueplay tuning of ${room.name}.`,
                    action: 'Remove surrounds',
                    confirm: () =>
                      void run('remove_surrounds', { room: room.id }).then((result) => {
                        done(result, 'Surrounds removed.');
                      }),
                  });
                }}
              >
                Remove surrounds
              </Button>
            )}
            {can.removableSubs.map((each) => (
              <Button
                key={each.id}
                onClick={() => {
                  setQuestion({
                    title: 'Remove the Sub?',
                    text: `${room.name} plays without it.`,
                    action: 'Remove Sub',
                    confirm: () =>
                      void run('remove_sub', { room: room.id, sub: each.id }).then((result) => {
                        done(result, 'Sub removed.');
                      }),
                  });
                }}
              >
                Remove {each.model}
              </Button>
            ))}
          </div>
          {question && (
            <Confirm
              title={question.title}
              action={question.action}
              onClose={() => {
                setQuestion(null);
              }}
              onConfirm={question.confirm}
            >
              <p>{question.text}</p>
            </Confirm>
          )}
        </div>
      )}
    </Loaded>
  );
}

const CONTROL_NAMES: Record<DeviceControlChange['setting'], string> = {
  statusLight: 'Status light',
  touchLock: 'Touch controls locked',
  irRepeater: 'Pass on the TV remote (IR repeater)',
  irFeedbackLight: 'Blink when the remote is heard',
};

function Device({ room }: { room: Room }) {
  const backend = useBackend();
  const { run } = useApp();
  const controls = useLoad(`device/${room.id}`, () => backend.call('get_device_controls', { room: room.id }));
  return (
    <Loaded {...controls}>
      {(values) => (
        <div>
          {(Object.keys(CONTROL_NAMES) as DeviceControlChange['setting'][]).map((setting) => {
            const value = values[setting];
            return (
              value !== null && (
                <Switch
                  key={setting}
                  label={CONTROL_NAMES[setting]}
                  checked={value}
                  onChange={(next) =>
                    void run('set_device_control', {
                      room: room.id,
                      change: { setting, value: next },
                    }).then(() => {
                      controls.reload();
                    })
                  }
                />
              )
            );
          })}
        </div>
      )}
    </Loaded>
  );
}

const SOURCE_NAMES: Record<AutoplaySource, string> = { tv: 'the TV', lineIn: 'line-in' };

function AutoplayOf({ room, source, system }: { room: Room; source: AutoplaySource; system: System }) {
  const backend = useBackend();
  const { run, settings } = useApp();
  const loaded = useLoad(`autoplay/${room.id}/${source}`, () =>
    backend.call('get_autoplay', { room: room.id, source }),
  );
  const change = async (autoplay: Autoplay) => {
    const done = await run('set_autoplay', { room: room.id, source, autoplay });
    loaded.reload();
    return done;
  };
  const what = SOURCE_NAMES[source];
  return (
    <Loaded {...loaded}>
      {(value) => (
        <div className="stack">
          <Select
            label={`When ${what} starts, play in`}
            value={value.room ?? ''}
            options={[
              ['', 'Nowhere: autoplay off'],
              ...sortRooms(system.rooms, settings).map((each) => [each.id, each.name] as const),
            ]}
            onChange={(next) => void change({ ...value, room: next || null })}
          />
          {value.room !== null && (
            <>
              <Switch
                label={`Start ${what} at a set volume`}
                checked={value.volume !== null}
                onChange={(on) => void change({ ...value, volume: on ? room.volume : null })}
              />
              {value.volume !== null && (
                <Setting
                  label={`Autoplay volume for ${what}`}
                  value={value.volume}
                  onSet={(volume) => change({ ...value, volume })}
                />
              )}
              <Switch
                label={`Include grouped rooms when ${what} starts`}
                checked={value.includeGroupedRooms}
                onChange={(includeGroupedRooms) => void change({ ...value, includeGroupedRooms })}
              />
            </>
          )}
        </div>
      )}
    </Loaded>
  );
}

function LineInForm({ room, value }: { room: Room; value: LineIn }) {
  const { run, say } = useApp();
  const [name, setName] = useState(value.name);
  const [level, setLevel] = useState(value.level);
  return (
    <form
      className="stack"
      aria-label="Line-in"
      onSubmit={(event) => {
        event.preventDefault();
        void run('set_line_in', { room: room.id, name: name.trim(), level }).then((done) => {
          if (done) say('Line-in saved.');
        });
      }}
    >
      <TextField label="Line-in name" value={name} onChange={setName} maxLength={30} />
      <Setting
        label="Line-in level"
        value={level}
        max={12}
        onSet={(next) => {
          setLevel(next);
          return Promise.resolve(next);
        }}
      />
      <div className="row end">
        <Button type="submit">Save line-in</Button>
      </div>
    </form>
  );
}

function LineInOf({ room }: { room: Room }) {
  const backend = useBackend();
  const lineIn = useLoad(`line-in/${room.id}`, () => backend.call('get_line_in', { room: room.id }));
  return <Loaded {...lineIn}>{(value) => <LineInForm room={room} value={value} />}</Loaded>;
}

const ROLE_NAMES: Record<PlayerRole, string> = {
  primary: 'Main speaker',
  pairRight: 'Right speaker',
  surroundLeft: 'Left surround',
  surroundRight: 'Right surround',
  sub: 'Sub',
  other: 'Speaker',
};

function facts(device: DeviceDetails): [string, string | null][] {
  return [
    ['Model', [device.model, device.modelNumber].filter(Boolean).join(' ')],
    ['Address', device.address],
    ['Hardware address', device.macAddress],
    ['Serial number', device.serialNumber],
    ['Software', device.softwareVersion],
    ['Hardware', device.hardwareVersion],
    ['Connection', { wired: 'Cable', wireless: 'Wi-Fi', unknown: null }[device.connection]],
    ['Microphone', { none: null, on: 'On', off: 'Off' }[device.microphone]],
    ['Battery', device.battery ? `${device.battery.percent}%` : null],
  ];
}

function Details({ room }: { room: Room }) {
  const backend = useBackend();
  const details = useLoad(`details/${room.id}`, () => backend.call('get_device_details', { room: room.id }));
  return (
    <Loaded {...details}>
      {(devices) => (
        <div className="stack">
          {devices.map((device) => (
            <div key={device.id} className="stack">
              <p className="label">{ROLE_NAMES[device.role]}</p>
              <dl className="facts">
                {facts(device).map(
                  ([term, value]) =>
                    value !== null && [<dt key={term}>{term}</dt>, <dd key={`${term}-value`}>{value}</dd>],
                )}
              </dl>
            </div>
          ))}
          <p className="muted small">Shown on this PC only.</p>
        </div>
      )}
    </Loaded>
  );
}

function Part({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="section" aria-label={title}>
      <h4 className="label">{title}</h4>
      {children}
    </section>
  );
}

function RoomSetup({ room, system }: { room: Room; system: System }) {
  const { run, say, refresh } = useApp();
  const [name, setName] = useState(room.name);
  const [details, setDetails] = useState(false);
  return (
    <div className="panel">
      <form
        className="row end"
        onSubmit={(event) => {
          event.preventDefault();
          void run('rename_room', { room: room.id, name: name.trim() }).then((done) => {
            if (!done) return;
            say('Room renamed.');
            void refresh();
          });
        }}
      >
        <TextField label="Room name" value={name} onChange={setName} maxLength={40} />
        <Button type="submit">Rename</Button>
      </form>
      <Part title="Bonded speakers">
        <Bonding room={room} system={system} />
      </Part>
      <Part title="Lights and buttons">
        <Device room={room} />
      </Part>
      {(room.capabilities.tv || room.capabilities.lineIn) && (
        <Part title="Autoplay">
          {room.capabilities.tv && <AutoplayOf room={room} source="tv" system={system} />}
          {room.capabilities.lineIn && <AutoplayOf room={room} source="lineIn" system={system} />}
        </Part>
      )}
      {room.capabilities.lineIn && (
        <Part title="Line-in">
          <LineInOf room={room} />
        </Part>
      )}
      <Part title="System details">
        <div className="row">
          <Button
            aria-expanded={details}
            onClick={() => {
              setDetails(!details);
            }}
          >
            {details ? 'Hide details' : 'Show details'}
          </Button>
        </div>
        {details && <Details room={room} />}
      </Part>
    </div>
  );
}

function Speakers({ settings }: { settings: Settings }) {
  const { run, say, refresh, reloadSettings, loading } = useApp();
  return (
    <section className="section" aria-label="Speakers">
      <h3>Speakers</h3>
      {settings.manualSpeakers.length > 0 && (
        <ul className="list" aria-label="Speakers added by address">
          {settings.manualSpeakers.map((address) => (
            <li key={address} className="item">
              <span className="titles">
                <span className="title mono small">{address}</span>
              </span>
              <IconButton
                label={`Forget ${address}`}
                icon="trash"
                onClick={() =>
                  void run('remove_speaker', { address }).then(() => {
                    reloadSettings();
                  })
                }
              />
            </li>
          ))}
        </ul>
      )}
      <AddSpeaker />
      <div className="row">
        <Button disabled={loading} onClick={() => void refresh('discover')}>
          {loading ? 'Searching…' : 'Search again'}
        </Button>
        <Button
          onClick={() =>
            void run('check_speaker_update').then((done) => {
              if (!done) return;
              const { available, version } = done.value;
              say(
                available
                  ? `Speaker software ${version ?? ''} is available. Install it with the Sonos app.`
                  : 'Your speakers are up to date.',
              );
            })
          }
        >
          Check speaker software
        </Button>
      </div>
    </section>
  );
}

export function RoomSettings({ system, settings }: { system: System; settings: Settings }) {
  const { run } = useApp();
  const [open, setOpen] = useState<RoomId | null>(null);
  const rooms = sortRooms(system.rooms, settings);
  const { pinnedRooms, hiddenRooms } = settings;

  const save = (setting: 'roomOrder' | 'pinnedRooms' | 'hiddenRooms', value: RoomId[]) =>
    void run('change_setting', { change: { setting, value } });
  const toggle = (list: RoomId[], id: RoomId) =>
    list.includes(id) ? list.filter((each) => each !== id) : [...list, id];
  const swap = (a: number, b: number) => {
    const ids = rooms.map((room) => room.id);
    const [first, second] = [ids[a], ids[b]];
    if (first === undefined || second === undefined) return;
    ids[a] = second;
    ids[b] = first;
    save('roomOrder', ids);
  };
  /** A pinned room cannot move below an unpinned one. */
  const movable = (a: number, b: number) =>
    rooms[b] !== undefined && pinnedRooms.includes(rooms[a]?.id ?? '') === pinnedRooms.includes(rooms[b].id);

  return (
    <div className="stack">
      <Select
        label="Default room"
        value={settings.defaultRoom ?? ''}
        options={[['', 'The one that is playing'], ...rooms.map((room) => [room.id, room.name] as const)]}
        onChange={(id) =>
          void run('change_setting', { change: { setting: 'defaultRoom', value: id || null } })
        }
      />
      <ul className="stack" aria-label="Rooms">
        {rooms.map((room, index) => (
          <li key={room.id} className="card">
            <div className="row">
              <div className="titles grow">
                <h3 className="title">{room.name}</h3>
                <span className="sub">{[room.model, bondedNote(room)].filter(Boolean).join(' · ')}</span>
              </div>
              <IconButton
                label={`Move ${room.name} up`}
                icon="up"
                disabled={!movable(index, index - 1)}
                onClick={() => {
                  swap(index, index - 1);
                }}
              />
              <IconButton
                label={`Move ${room.name} down`}
                icon="down"
                disabled={!movable(index, index + 1)}
                onClick={() => {
                  swap(index, index + 1);
                }}
              />
            </div>
            <div className="row">
              <Button
                aria-label={`Pin ${room.name}`}
                aria-pressed={pinnedRooms.includes(room.id)}
                onClick={() => {
                  save('pinnedRooms', toggle(pinnedRooms, room.id));
                }}
              >
                Pin
              </Button>
              <Button
                aria-label={`Hide ${room.name}`}
                aria-pressed={hiddenRooms.includes(room.id)}
                onClick={() => {
                  save('hiddenRooms', toggle(hiddenRooms, room.id));
                }}
              >
                Hide
              </Button>
              <span className="grow" />
              <Button
                aria-label={`Set up ${room.name}`}
                aria-expanded={open === room.id}
                onClick={() => {
                  setOpen(open === room.id ? null : room.id);
                }}
              >
                Set up
              </Button>
            </div>
            {open === room.id && <RoomSetup room={room} system={system} />}
          </li>
        ))}
      </ul>
      <Speakers settings={settings} />
    </div>
  );
}
