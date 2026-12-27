// Now playing: the track, its controls, the sleep timer and the source.
import { useState } from 'react';

import { Button, IconButton, Select, Slider, Switch } from '../components/controls';
import { Art, GroupVolume, PlayButton, usePosition } from '../components/playback';
import type { Group, RepeatMode, Room, SourceChoice, System } from '../contract';
import { duration, groupName, roomName, sourceLabel } from '../format';
import { useApp } from '../state';

const SKIP_BACK = -15;
const SKIP_FORWARD = 30;
const SLEEP_MINUTES = [15, 30, 45, 60, 90, 120];

const NEXT_REPEAT: Record<RepeatMode, RepeatMode> = { off: 'all', all: 'one', one: 'off' };
const REPEAT_LABEL: Record<RepeatMode, string> = {
  off: 'Repeat: off',
  all: 'Repeat: all',
  one: 'Repeat: one track',
};

function Position({ group }: { group: Group }) {
  const { run } = useApp();
  const position = usePosition(group);
  const { durationSeconds, actions } = group.playback;
  if (position === null || durationSeconds === null) return null;
  return (
    <div className="setting">
      <Slider
        label="Position in the track"
        value={position}
        max={durationSeconds}
        wheelStep={5}
        disabled={!actions.seek}
        format={(seconds) => `${duration(seconds)} / ${duration(durationSeconds)}`}
        onSet={(seconds) => run('seek', { room: group.coordinator, seconds })}
      />
    </div>
  );
}

function Transport({ group, name }: { group: Group; name: string }) {
  const { run } = useApp();
  const { actions, shuffle, repeat } = group.playback;
  const room = group.coordinator;
  return (
    <div className="transport">
      {actions.shuffle && (
        <IconButton
          label="Shuffle"
          icon="shuffle"
          aria-pressed={shuffle}
          onClick={() => void run('set_shuffle', { room, on: !shuffle })}
        />
      )}
      {actions.previous && (
        <IconButton
          label="Previous track"
          icon="previous"
          onClick={() => void run('previous_track', { room })}
        />
      )}
      {actions.seek && (
        <IconButton
          label={`Back ${-SKIP_BACK} seconds`}
          icon="back"
          onClick={() => void run('skip', { room, seconds: SKIP_BACK })}
        />
      )}
      <PlayButton group={group} name={name} primary />
      {actions.seek && (
        <IconButton
          label={`Forward ${SKIP_FORWARD} seconds`}
          icon="forward"
          onClick={() => void run('skip', { room, seconds: SKIP_FORWARD })}
        />
      )}
      {actions.next && (
        <IconButton label="Next track" icon="next" onClick={() => void run('next_track', { room })} />
      )}
      {actions.repeat && (
        <IconButton
          label={REPEAT_LABEL[repeat]}
          icon="repeat"
          aria-pressed={repeat !== 'off'}
          onClick={() => void run('set_repeat', { room, mode: NEXT_REPEAT[repeat] })}
        />
      )}
    </div>
  );
}

function SleepTimer({ group }: { group: Group }) {
  const { run, say } = useApp();
  const left = group.playback.sleepTimerSeconds;
  // Only the button sets it: the arrow keys pass every choice on the way to the one that is meant.
  const [chosen, setChosen] = useState('30');
  const set = (minutes: number | null) =>
    void run('set_sleep_timer', { room: group.coordinator, minutes }).then((done) => {
      if (done) say(minutes === null ? 'Sleep timer off.' : `Stops in ${minutes} minutes.`);
    });
  return (
    <div className="row end">
      <Select
        label={left === null ? 'Sleep timer' : `Sleep timer: ${duration(left)} left`}
        value={chosen}
        options={SLEEP_MINUTES.map((minutes) => [String(minutes), `${minutes} minutes`] as const)}
        onChange={setChosen}
      />
      <Button
        onClick={() => {
          set(Number(chosen));
        }}
      >
        {left === null ? 'Start timer' : 'Restart timer'}
      </Button>
      {left !== null && (
        <Button
          onClick={() => {
            set(null);
          }}
        >
          Turn off timer
        </Button>
      )}
    </div>
  );
}

/** Switch between the queue, the TV and a line-in. */
function Sources({ group, system }: { group: Group; system: System }) {
  const { run } = useApp();
  const { source } = group.playback;
  const members = system.rooms.filter((room) => group.members.includes(room.id));
  const tv = members.find((room) => room.capabilities.tv);
  const lineIns = system.rooms.filter((room) => room.capabilities.lineIn);
  // After radio, the queue is the way back even in a home without a TV or a line-in.
  if (!tv && lineIns.length === 0 && source.kind === 'queue') return null;
  const switchTo = (room: Room | string, choice: SourceChoice) =>
    void run('switch_source', { room: typeof room === 'string' ? room : room.id, source: choice });
  return (
    <div className="setting" role="group" aria-label="Source">
      <span className="label" aria-hidden="true">
        Source
      </span>
      <div className="row">
        <Button
          aria-pressed={source.kind === 'queue'}
          onClick={() => {
            switchTo(group.coordinator, { kind: 'queue' });
          }}
        >
          Queue
        </Button>
        {tv && (
          <Button
            aria-pressed={source.kind === 'tv'}
            onClick={() => {
              switchTo(tv, { kind: 'tv' });
            }}
          >
            TV
          </Button>
        )}
        {lineIns.map((room) => (
          <Button
            key={room.id}
            aria-pressed={source.kind === 'lineIn' && source.room === room.id}
            onClick={() => {
              switchTo(group.coordinator, { kind: 'lineIn', room: room.id });
            }}
          >
            Line-in: {roomName(system.rooms, room.id)}
          </Button>
        ))}
      </div>
    </div>
  );
}

export function Playing({ system }: { system: System }) {
  const { group, run, show, say } = useApp();
  if (!group) return null;
  const name = groupName(group, system.rooms);
  const { track, source, actions, crossfade } = group.playback;
  const byline = [track?.artist, track?.album].filter(Boolean).join(' · ');

  return (
    <div className="page">
      <Art art={track?.art} large />
      <div className="stack">
        <p className="label status">
          {group.playback.state === 'playing' && <span className="dot" aria-hidden="true" />}
          {sourceLabel(source, system.rooms)} · {name}
        </p>
        <h2>{track?.title ?? 'Nothing playing'}</h2>
        {byline && <p className="muted">{byline}</p>}
        {track?.station && track.station !== track.title && <p className="muted small">{track.station}</p>}
        {source.kind === 'none' && (
          <div className="row">
            <Button
              tone="primary"
              onClick={() => {
                show('music');
              }}
            >
              Choose music
            </Button>
          </div>
        )}
      </div>
      <Position key={`${group.coordinator}/${track?.title ?? ''}`} group={group} />
      <Transport group={group} name={name} />
      <div className="setting">
        <span className="label" aria-hidden="true">
          Volume
        </span>
        <GroupVolume group={group} system={system} />
      </div>
      {actions.crossfade && (
        <Switch
          label="Crossfade"
          checked={crossfade}
          onChange={(on) => void run('set_crossfade', { room: group.coordinator, on })}
        />
      )}
      <SleepTimer group={group} />
      <Sources group={group} system={system} />
      <div className="row">
        {/* Only what comes from a queue or a station can be found again. */}
        {track && (source.kind === 'queue' || source.kind === 'radio') && (
          <Button
            onClick={() =>
              void run('add_playing_to_favorites', { room: group.coordinator }).then((done) => {
                if (done) say(`${track.station ?? track.title} added to favorites.`);
              })
            }
          >
            Add to favorites
          </Button>
        )}
        <Button
          icon="queue"
          onClick={() => {
            show('queue');
          }}
        >
          Show queue
        </Button>
        <Button
          icon="sound"
          onClick={() => {
            show('sound');
          }}
        >
          Sound settings
        </Button>
      </div>
    </div>
  );
}
