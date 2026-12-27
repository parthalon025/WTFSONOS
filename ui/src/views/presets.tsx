// Presets: rooms, volumes, what to play and sound settings, recalled with one press.
import { useState } from 'react';

import { Button, Check, IconButton, Select, Slider, Switch, TextField } from '../components/controls';
import { Confirm, Empty, Loaded } from '../components/feedback';
import {
  type Item,
  type Preset,
  type PresetContents,
  type PresetId,
  type PresetRoom,
  type System,
  useBackend,
} from '../contract';
import { roomName, sortRooms } from '../format';
import { useApp, useLoad } from '../state';

function PresetForm({
  preset,
  system,
  content,
  onSave,
  onCancel,
}: {
  preset: PresetContents;
  system: System;
  content: Item[];
  onSave: (preset: PresetContents) => void;
  onCancel: () => void;
}) {
  const { settings } = useApp();
  const [name, setName] = useState(preset.name);
  const [rooms, setRooms] = useState(preset.rooms);
  const [item, setItem] = useState(preset.item);
  const kept = preset.item && !content.some((each) => each.id === preset.item?.id) ? preset.item : null;

  const update = (id: string, next: Partial<PresetRoom>) => {
    setRooms((old) => old.map((entry) => (entry.room === id ? { ...entry, ...next } : entry)));
  };

  return (
    <form
      className="card"
      aria-label="Preset"
      onSubmit={(event) => {
        event.preventDefault();
        onSave({ name: name.trim(), rooms, item });
      }}
    >
      <TextField label="Preset name" value={name} onChange={setName} maxLength={60} />
      <fieldset className="checks">
        <legend>Rooms and volumes</legend>
        <ul>
          {sortRooms(system.rooms, settings).map((room) => {
            const entry = rooms.find((each) => each.room === room.id);
            return (
              <li key={room.id}>
                <Check
                  label={entry?.sound.length ? `${room.name} (with sound settings)` : room.name}
                  checked={entry !== undefined}
                  onChange={(checked) => {
                    setRooms(
                      checked
                        ? [...rooms, { room: room.id, volume: room.volume, sound: [] }]
                        : rooms.filter((each) => each.room !== room.id),
                    );
                  }}
                />
                {entry && (
                  <div className="row">
                    <Check
                      label="Set volume"
                      checked={entry.volume !== null}
                      onChange={(checked) => {
                        update(room.id, { volume: checked ? room.volume : null });
                      }}
                    />
                    {entry.volume !== null && (
                      <div className="grow">
                        <Slider
                          label={`Preset volume, ${room.name}`}
                          value={entry.volume}
                          onSet={(volume) => {
                            update(room.id, { volume });
                            return Promise.resolve(volume);
                          }}
                        />
                      </div>
                    )}
                  </div>
                )}
              </li>
            );
          })}
        </ul>
      </fieldset>
      <Select
        label="Play"
        value={item?.id ?? ''}
        options={[
          ['', 'Nothing: only group the rooms'],
          ...(kept ? [[kept.id, kept.title] as const] : []),
          ...content.map((each) => [each.id, each.title] as const),
        ]}
        onChange={(id) => {
          const chosen = content.find((each) => each.id === id) ?? (kept?.id === id ? kept : null);
          setItem(chosen ? { id: chosen.id, title: chosen.title, shuffle: item?.shuffle ?? false } : null);
        }}
      />
      {item && (
        <Switch
          label="Shuffle"
          checked={item.shuffle}
          onChange={(shuffle) => {
            setItem({ ...item, shuffle });
          }}
        />
      )}
      <div className="row end">
        <Button onClick={onCancel}>Cancel</Button>
        <Button type="submit" tone="primary" disabled={rooms.length === 0}>
          Save preset
        </Button>
      </div>
    </form>
  );
}

export function Presets({ system }: { system: System }) {
  const backend = useBackend();
  const { run, say, room } = useApp();
  const presets = useLoad('presets', () => backend.call('list_presets'), ['presets']);
  const content = useLoad(
    'preset-content',
    async () => {
      const [favorites, playlists] = await Promise.all([
        backend.call('list_favorites'),
        backend.call('list_playlists'),
      ]);
      return [...favorites, ...playlists].filter((item) => item.playable);
    },
    ['favorites', 'playlists'],
  );
  const [editing, setEditing] = useState<{ id: PresetId | null; preset: PresetContents } | null>(null);
  const [deleting, setDeleting] = useState<Preset | null>(null);

  const detail = (preset: Preset) =>
    [preset.rooms.map((entry) => roomName(system.rooms, entry.room)).join(' + '), preset.item?.title]
      .filter(Boolean)
      .join(' · ');

  return (
    <div className="page">
      <div className="row">
        <h2 className="grow">Presets</h2>
        {room && (
          <Button
            icon="plus"
            onClick={() =>
              void run('capture_preset', { room: room.id, name: '' }).then((done) => {
                if (done) setEditing({ id: null, preset: done.value });
              })
            }
          >
            New preset
          </Button>
        )}
      </div>
      <p className="muted small">A new preset starts from what the chosen room’s group is doing now.</p>
      {editing && (
        <PresetForm
          key={editing.id ?? 'new'}
          preset={editing.preset}
          system={system}
          content={content.data ?? []}
          onCancel={() => {
            setEditing(null);
          }}
          onSave={(preset) =>
            void run('save_preset', { id: editing.id, preset }).then((done) => {
              if (!done) return;
              say(`Saved ${done.value.name}.`);
              setEditing(null);
            })
          }
        />
      )}
      <Loaded {...presets}>
        {(list) =>
          list.length === 0 ? (
            <Empty>No presets yet.</Empty>
          ) : (
            <ul className="list" aria-label="Presets">
              {list.map((preset) => (
                <li key={preset.id} className="item">
                  <span className="titles">
                    <span className="title">{preset.name}</span>
                    <span className="sub">{detail(preset)}</span>
                  </span>
                  <IconButton
                    label={`Start ${preset.name}`}
                    icon="play"
                    onClick={() =>
                      void run('apply_preset', { id: preset.id }).then((done) => {
                        if (done) say(`${preset.name} is set.`);
                      })
                    }
                  />
                  <Button
                    aria-label={`Edit ${preset.name}`}
                    onClick={() => {
                      const { id, ...contents } = preset;
                      setEditing({ id, preset: contents });
                    }}
                  >
                    Edit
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
          )
        }
      </Loaded>
      {deleting && (
        <Confirm
          title={`Delete ${deleting.name}?`}
          action="Delete"
          onClose={() => {
            setDeleting(null);
          }}
          onConfirm={() => void run('delete_preset', { id: deleting.id })}
        >
          <p>The preset is removed from this PC.</p>
        </Confirm>
      )}
    </div>
  );
}
