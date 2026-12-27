// Sound settings of one room. A control appears only when the room reports a value for it.
import { useState } from 'react';

import { Button, Segments, Select, Setting, type SliderProps, Switch } from '../components/controls';
import { Confirm, Loaded } from '../components/feedback';
import { type Room, type Sound as Values, type SoundChange, type System, useBackend } from '../contract';
import { sortRooms } from '../format';
import { useApp, useLoad } from '../state';

const signed = (value: number) => (value > 0 ? `+${value}` : String(value));

const balanceWords = (value: number) =>
  value === 0 ? 'Center' : value < 0 ? `Left ${-value}` : `Right ${value}`;

const CROSSOVERS = [0, 50, 60, 70, 80, 90, 100, 110];

function speechOptions(levels: number): (readonly [number, string])[] {
  if (levels <= 1) {
    return [
      [0, 'Off'],
      [1, 'On'],
    ];
  }
  const names = ['Off', 'Low', 'Medium', 'High', 'Max'];
  return Array.from({ length: levels + 1 }, (_, level) => [level, names[level] ?? String(level)] as const);
}

type NumberSetting = Extract<SoundChange, { value: number }>['setting'];

function Controls({ room, values, reload }: { room: Room; values: Values; reload: () => void }) {
  const { run } = useApp();
  const [confirmFixed, setConfirmFixed] = useState(false);

  const change = async (next: SoundChange) => {
    const done = await run('set_sound', { room: room.id, change: next });
    reload();
    return done;
  };

  const level = (
    setting: NumberSetting,
    label: string,
    value: number | null,
    range: { min: number; max: number },
    format: SliderProps['format'] = signed,
  ) =>
    value !== null && (
      <Setting
        label={label}
        value={value}
        {...range}
        format={format}
        onSet={(next) => change({ setting, value: next })}
      />
    );

  const toggle = (
    setting: Extract<SoundChange, { value: boolean }>['setting'],
    label: string,
    value: boolean | null,
  ) =>
    value !== null && (
      <Switch label={label} checked={value} onChange={(next) => void change({ setting, value: next })} />
    );

  const theater = values.nightSound !== null || values.speechEnhancement !== null || values.lipSync !== null;

  return (
    <>
      <section className="section" aria-label="Tone">
        <h3>Tone</h3>
        {level('bass', 'Bass', values.bass, { min: -10, max: 10 })}
        {level('treble', 'Treble', values.treble, { min: -10, max: 10 })}
        {level('balance', 'Balance', values.balance, { min: -100, max: 100 }, balanceWords)}
        {toggle('loudness', 'Loudness', values.loudness)}
        <div className="row end">
          <Button
            onClick={() =>
              void run('reset_sound', { room: room.id }).then(() => {
                reload();
              })
            }
          >
            Reset tone
          </Button>
        </div>
      </section>

      {theater && (
        <section className="section" aria-label="Home theater">
          <h3>Home theater</h3>
          {toggle('nightSound', 'Night Sound', values.nightSound)}
          {values.speechEnhancement !== null && (
            <Segments
              label="Speech Enhancement"
              value={values.speechEnhancement}
              options={speechOptions(room.capabilities.speechEnhancementLevels)}
              onChange={(value) => void change({ setting: 'speechEnhancement', value })}
            />
          )}
          {level('lipSync', 'Lip sync delay', values.lipSync, { min: 0, max: 5 }, String)}
        </section>
      )}

      {values.surroundsEnabled !== null && (
        <section className="section" aria-label="Surrounds">
          <h3>Surrounds</h3>
          {toggle('surroundsEnabled', 'Surround speakers', values.surroundsEnabled)}
          {level('surroundTvLevel', 'Surround TV level', values.surroundTvLevel, { min: -15, max: 15 })}
          {level('surroundMusicLevel', 'Surround music level', values.surroundMusicLevel, {
            min: -15,
            max: 15,
          })}
          {values.surroundMusicMode !== null && (
            <Segments
              label="Surround music"
              value={values.surroundMusicMode}
              options={[
                ['ambient', 'Ambient'],
                ['full', 'Full'],
              ]}
              onChange={(value) => void change({ setting: 'surroundMusicMode', value })}
            />
          )}
        </section>
      )}

      {values.subEnabled !== null && (
        <section className="section" aria-label="Sub">
          <h3>Sub</h3>
          {toggle('subEnabled', 'Sub', values.subEnabled)}
          {level('subLevel', 'Sub level', values.subLevel, { min: -15, max: 15 })}
          {values.subCrossover !== null && (
            <Select
              label="Sub crossover"
              value={String(values.subCrossover)}
              options={[...new Set([...CROSSOVERS, values.subCrossover])]
                .toSorted((a, b) => a - b)
                .map((hz) => [String(hz), hz === 0 ? 'Automatic' : `${hz} Hz`] as const)}
              onChange={(value) => void change({ setting: 'subCrossover', value: Number(value) })}
            />
          )}
        </section>
      )}

      {(values.heightLevel !== null || values.trueplay !== null) && (
        <section className="section" aria-label="Tuning">
          <h3>Tuning</h3>
          {level('heightLevel', 'Height level', values.heightLevel, { min: -10, max: 10 })}
          {toggle('trueplay', 'Trueplay tuning', values.trueplay)}
        </section>
      )}

      {(values.volumeLimit !== null || values.outputFixed !== null) && (
        <section className="section" aria-label="Limits">
          <h3>Limits</h3>
          {level('volumeLimit', 'Volume limit', values.volumeLimit, { min: 1, max: 100 }, String)}
          {values.volumeLimit !== null && (
            <p className="muted small">Full volume plays no louder than this, from every app.</p>
          )}
          {values.outputFixed !== null && (
            <Switch
              label="Fixed line-out level"
              checked={values.outputFixed}
              onChange={(value) => {
                if (value) setConfirmFixed(true);
                else void change({ setting: 'outputFixed', value });
              }}
            />
          )}
        </section>
      )}
      {confirmFixed && (
        <Confirm
          title="Fix the line-out level?"
          action="Fix level"
          onClose={() => {
            setConfirmFixed(false);
          }}
          onConfirm={() => void change({ setting: 'outputFixed', value: true })}
        >
          <p>The output jumps to full level. Turn your amplifier down first.</p>
        </Confirm>
      )}
    </>
  );
}

function RoomSound({ room }: { room: Room }) {
  const backend = useBackend();
  const sound = useLoad(`sound/${room.id}`, () => backend.call('get_sound', { room: room.id }));
  return (
    <Loaded {...sound}>{(values) => <Controls room={room} values={values} reload={sound.reload} />}</Loaded>
  );
}

export function Sound({ system }: { system: System }) {
  const { room, selectRoom, settings } = useApp();
  if (!room) return null;
  return (
    <div className="page">
      <h2>Sound</h2>
      <Select
        label="Sound settings for"
        value={room.id}
        options={sortRooms(system.rooms, settings).map((each) => [each.id, each.name] as const)}
        onChange={selectRoom}
      />
      <RoomSound key={room.id} room={room} />
    </div>
  );
}
