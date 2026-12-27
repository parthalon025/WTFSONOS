// Alarms and the clock they use.
import { useState } from 'react';

import {
  Button,
  Check,
  IconButton,
  Select,
  Setting,
  Switch,
  TextField,
  useFormFocus,
} from '../components/controls';
import { Confirm, Empty, Loaded } from '../components/feedback';
import { useSavedMusic } from '../components/ItemList';
import {
  type Alarm,
  type AlarmSettings,
  type Clock,
  type DateOrder,
  type Item,
  type Recurrence,
  type RepeatMode,
  type System,
  useBackend,
} from '../contract';
import { DAY_NAMES, recurrenceLabel, roomName, sortRooms } from '../format';
import { useApp, useLoad } from '../state';

const DURATIONS = [15, 30, 60, 120];
const SNOOZE_MINUTES = 9;

function AlarmForm({
  alarm,
  system,
  sounds,
  onSave,
  onCancel,
}: {
  alarm: AlarmSettings;
  system: System;
  sounds: Item[];
  onSave: (alarm: AlarmSettings) => void;
  onCancel: () => void;
}) {
  const { settings } = useApp();
  const [draft, setDraft] = useState(alarm);
  const form = useFormFocus();
  const change = (next: Partial<AlarmSettings>) => {
    setDraft({ ...draft, ...next });
  };
  const days = draft.recurrence.kind === 'days' ? draft.recurrence.days : [];
  // An alarm can play something that is in no list here; keep it as a choice.
  const kept = alarm.item && !sounds.some((item) => item.id === alarm.item) ? alarm.item : null;

  return (
    <form
      ref={form}
      className="card"
      aria-label="Alarm"
      onSubmit={(event) => {
        event.preventDefault();
        onSave(draft);
      }}
    >
      <div className="row">
        <TextField
          label="Time"
          type="time"
          value={draft.time}
          onChange={(time) => {
            change({ time });
          }}
        />
        <Select
          label="Room"
          value={draft.room}
          options={sortRooms(system.rooms, settings).map((room) => [room.id, room.name] as const)}
          onChange={(room) => {
            change({ room });
          }}
        />
      </div>
      <Select
        label="Repeat"
        value={draft.recurrence.kind}
        options={[
          ['once', 'Once'],
          ['daily', 'Every day'],
          ['weekdays', 'Weekdays'],
          ['weekends', 'Weekends'],
          ['days', 'Chosen days'],
        ]}
        onChange={(kind: Recurrence['kind']) => {
          change({ recurrence: kind === 'days' ? { kind, days: [1] } : { kind } });
        }}
      />
      {draft.recurrence.kind === 'days' && (
        <fieldset className="segments">
          <legend>Days</legend>
          <div className="grid">
            {DAY_NAMES.map((name, day) => (
              <Check
                key={name}
                label={name}
                checked={days.includes(day)}
                onChange={(checked) => {
                  const next = checked ? [...days, day] : days.filter((each) => each !== day);
                  change({ recurrence: { kind: 'days', days: next.toSorted((a, b) => a - b) } });
                }}
              />
            ))}
          </div>
        </fieldset>
      )}
      <Select
        label="Sound"
        value={draft.item ?? ''}
        options={[
          ['', 'Sonos chime'],
          ...(kept ? [[kept, 'Keep the current sound'] as const] : []),
          ...sounds.map((item) => [item.id, item.title] as const),
        ]}
        onChange={(item) => {
          change({ item: item || null });
        }}
      />
      <Setting
        label="Alarm volume"
        value={draft.volume}
        onSet={(volume) => {
          setDraft((old) => ({ ...old, volume }));
          return Promise.resolve(volume);
        }}
      />
      <Select
        label="Stops after"
        value={String(draft.durationMinutes ?? '')}
        options={[
          ['', 'Never'],
          ...[...new Set([...DURATIONS, ...(draft.durationMinutes ? [draft.durationMinutes] : [])])]
            .toSorted((a, b) => a - b)
            .map((minutes) => [String(minutes), `${minutes} minutes`] as const),
        ]}
        onChange={(minutes) => {
          change({ durationMinutes: minutes ? Number(minutes) : null });
        }}
      />
      <Select
        label="When it ends"
        value={draft.repeat}
        options={[
          ['off', 'Stop'],
          ['all', 'Start again'],
          ['one', 'Repeat the first track'],
        ]}
        onChange={(repeat: RepeatMode) => {
          change({ repeat });
        }}
      />
      <Switch
        label="Shuffle"
        checked={draft.shuffle}
        onChange={(shuffle) => {
          change({ shuffle });
        }}
      />
      <Switch
        label="Include grouped rooms"
        checked={draft.includeGroupedRooms}
        onChange={(includeGroupedRooms) => {
          change({ includeGroupedRooms });
        }}
      />
      <div className="row end">
        <Button onClick={onCancel}>Cancel</Button>
        <Button type="submit" tone="primary" disabled={draft.recurrence.kind === 'days' && days.length === 0}>
          Save alarm
        </Button>
      </div>
    </form>
  );
}

function ClockSettings() {
  const backend = useBackend();
  const { run } = useApp();
  const clock = useLoad('clock', () => backend.call('get_clock'));
  const change = (next: Clock) =>
    void run('set_clock', { clock: next }).then(() => {
      clock.reload();
    });
  return (
    <section className="section" aria-label="Clock">
      <h3>Clock</h3>
      <Loaded {...clock}>
        {(value) => (
          <>
            <Switch
              label="24-hour clock"
              checked={value.twentyFourHour}
              onChange={(twentyFourHour) => {
                change({ ...value, twentyFourHour });
              }}
            />
            <Switch
              label="Adjust for daylight saving"
              checked={value.adjustForDaylightSaving}
              onChange={(adjustForDaylightSaving) => {
                change({ ...value, adjustForDaylightSaving });
              }}
            />
            <Select
              label="Date order"
              value={value.dateOrder}
              options={[
                ['dayMonthYear', 'Day, month, year'],
                ['monthDayYear', 'Month, day, year'],
                ['yearMonthDay', 'Year, month, day'],
              ]}
              onChange={(dateOrder: DateOrder) => {
                change({ ...value, dateOrder });
              }}
            />
          </>
        )}
      </Loaded>
    </section>
  );
}

function settingsOf(alarm: Alarm): AlarmSettings {
  const { room, enabled, time, recurrence, durationMinutes, volume, item, shuffle, repeat } = alarm;
  const { includeGroupedRooms } = alarm;
  return {
    room,
    enabled,
    time,
    recurrence,
    durationMinutes,
    volume,
    item,
    shuffle,
    repeat,
    includeGroupedRooms,
  };
}

export function Alarms({ system }: { system: System }) {
  const backend = useBackend();
  const { run, say, room } = useApp();
  const alarms = useLoad('alarms', () => backend.call('list_alarms'), ['alarms']);
  const sounds = useSavedMusic();
  const [editing, setEditing] = useState<Alarm | 'new' | null>(null);
  const [deleting, setDeleting] = useState<Alarm | null>(null);

  const fresh: AlarmSettings = {
    room: room?.id ?? '',
    enabled: true,
    time: '07:00',
    recurrence: { kind: 'daily' },
    durationMinutes: 60,
    volume: 15,
    item: null,
    shuffle: false,
    repeat: 'off',
    includeGroupedRooms: false,
  };

  const save = (settings: AlarmSettings) => {
    const saving =
      editing === 'new' || editing === null
        ? run('create_alarm', { alarm: settings })
        : run('update_alarm', { id: editing.id, alarm: settings });
    void saving.then((done) => {
      if (!done) return;
      say('Alarm saved.');
      setEditing(null);
    });
  };

  return (
    <div className="page">
      <div className="row">
        <h2 className="grow">Alarms</h2>
        <Button
          icon="plus"
          onClick={() => {
            setEditing('new');
          }}
        >
          New alarm
        </Button>
      </div>
      {editing !== null && (
        <AlarmForm
          key={editing === 'new' ? 'new' : editing.id}
          alarm={editing === 'new' ? fresh : settingsOf(editing)}
          system={system}
          sounds={sounds}
          onSave={save}
          onCancel={() => {
            setEditing(null);
          }}
        />
      )}
      <Loaded {...alarms}>
        {(list) =>
          list.length === 0 ? (
            <Empty>No alarms.</Empty>
          ) : (
            <ul className="list" aria-label="Alarms">
              {list
                .toSorted((a, b) => a.time.localeCompare(b.time))
                .map((alarm) => {
                  const name = `${alarm.time} alarm in ${roomName(system.rooms, alarm.room)}`;
                  return (
                    <li key={alarm.id} className="item">
                      <span className="titles wrap">
                        <span className="title mono">{alarm.time}</span>
                        <span className="sub">
                          {roomName(system.rooms, alarm.room)} · {recurrenceLabel(alarm.recurrence)} ·{' '}
                          {alarm.soundTitle}
                        </span>
                      </span>
                      <Switch
                        label={<span className="visually-hidden">{name}</span>}
                        checked={alarm.enabled}
                        onChange={(enabled) => void run('set_alarm_enabled', { id: alarm.id, enabled })}
                      />
                      <Button
                        aria-label={`Edit ${name}`}
                        onClick={() => {
                          setEditing(alarm);
                        }}
                      >
                        Edit
                      </Button>
                      <IconButton
                        label={`Delete ${name}`}
                        icon="trash"
                        onClick={() => {
                          setDeleting(alarm);
                        }}
                      />
                    </li>
                  );
                })}
            </ul>
          )
        }
      </Loaded>
      {room && (
        <div className="row">
          <Button
            onClick={() =>
              void run('snooze_alarm', { room: room.id, minutes: SNOOZE_MINUTES }).then((done) => {
                if (done) say(`Snoozed for ${SNOOZE_MINUTES} minutes.`);
              })
            }
          >
            Snooze the alarm in {roomName(system.rooms, room.id)}
          </Button>
        </div>
      )}
      <ClockSettings />
      {deleting && (
        <Confirm
          title="Delete this alarm?"
          action="Delete"
          onClose={() => {
            setDeleting(null);
          }}
          onConfirm={() => void run('delete_alarm', { id: deleting.id })}
        >
          <p>
            The {deleting.time} alarm in {roomName(system.rooms, deleting.room)} is removed.
          </p>
        </Confirm>
      )}
    </div>
  );
}
