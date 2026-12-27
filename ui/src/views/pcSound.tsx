// Play what this PC plays on a Sonos room.
import { useEffect, useState } from 'react';

import { Button, Check, Select } from '../components/controls';
import { Loaded } from '../components/feedback';
import {
  type AudioOutput,
  type PcAudioState,
  type PcAudioStatus,
  type RoomId,
  type System,
  useBackend,
} from '../contract';
import { roomName, sortRooms } from '../format';
import { useApp, useLoad } from '../state';

function pcStateWords(state: PcAudioState, system: System): string {
  switch (state.kind) {
    case 'off':
      return 'Off';
    case 'waiting':
      return 'Ready: waiting for sound';
    case 'starting':
      return `Starting on ${roomName(system.rooms, state.room)}`;
    case 'streaming':
      return `Playing on ${roomName(system.rooms, state.room)}`;
    case 'releasing':
      return `Idle: ${roomName(system.rooms, state.room)} is released in ${state.seconds} seconds`;
    case 'failed':
      return state.message;
  }
}

/** The status of PC sound, kept current by its event. */
export function usePcAudio() {
  const backend = useBackend();
  const loaded = useLoad('pc-audio', () => backend.call('get_pc_audio'));
  const [latest, setLatest] = useState<PcAudioStatus | null>(null);
  useEffect(() => backend.on('pc-audio-changed', setLatest), [backend]);
  return { ...loaded, data: latest ?? loaded.data };
}

function Route({
  status,
  outputs,
  system,
}: {
  status: PcAudioStatus;
  outputs: AudioOutput[];
  system: System;
}) {
  const { run, say, room, settings, reloadSettings } = useApp();
  const usable = outputs.filter((output) => output.active);
  const spare = usable.find((output) => !output.isDefault) ?? usable[0];
  const [output, setOutput] = useState(status.route?.output ?? spare?.id ?? '');
  const [target, setTarget] = useState<RoomId>(status.route?.room ?? room?.id ?? '');
  const [rename, setRename] = useState(status.route?.renameOutput ?? false);
  const rooms = sortRooms(system.rooms, settings).map((each) => [each.id, each.name] as const);

  const save = (route: PcAudioStatus['route']) =>
    void run('set_pc_audio_route', { route }).then((done) => {
      if (!done) return;
      say(route ? 'Saved.' : 'PC sound is off, and the output is as it was.');
      reloadSettings();
    });

  return (
    <form
      className="section"
      aria-label="As a Windows output"
      onSubmit={(event) => {
        event.preventDefault();
        save({ output, room: target, renameOutput: rename });
      }}
    >
      <h3>As a Windows output</h3>
      <p className="muted small">
        Pick a spare output, one you do not otherwise use. When you choose it in Windows, every program plays
        in the room. Choose another output and the room is released.
      </p>
      {usable.length === 0 ? (
        <p className="muted">No sound output is available.</p>
      ) : (
        <>
          <Select
            label="Windows output"
            value={output}
            options={usable.map(
              (each) => [each.id, each.isDefault ? `${each.name} (in use now)` : each.name] as const,
            )}
            onChange={setOutput}
          />
          <Select label="Plays in" value={target} options={rooms} onChange={setTarget} />
          <Check label="Name the output after the room in Windows" checked={rename} onChange={setRename} />
          <div className="row end">
            {status.route && (
              <Button
                onClick={() => {
                  save(null);
                }}
              >
                Turn off
              </Button>
            )}
            <Button type="submit" tone="primary">
              Use this output
            </Button>
          </div>
        </>
      )}
    </form>
  );
}

export function PcSound({ system }: { system: System }) {
  const backend = useBackend();
  const { run, room } = useApp();
  const status = usePcAudio();
  const outputs = useLoad('outputs', () => backend.call('list_audio_outputs'));
  const state = status.data?.state;
  const busy = state?.kind === 'streaming' || state?.kind === 'starting' || state?.kind === 'releasing';

  return (
    <div className="page">
      <h2>PC sound</h2>
      <p className="notice">
        <span>
          Sound arrives a few seconds late: good for music, not for video or games. Windows may ask to let
          WTFSONOS on your network, so that the speaker can fetch the sound.
        </span>
      </p>
      <Loaded {...status}>
        {(value) => (
          <>
            <p className="status" role="status">
              {busy && <span className="dot" aria-hidden="true" />}
              <span>{pcStateWords(value.state, system)}</span>
            </p>
            <section className="section" aria-label="Send now">
              <h3>Send current sound</h3>
              <p className="muted small">No spare output needed. The sound also keeps playing on this PC.</p>
              <div className="row">
                {room && (
                  <Button onClick={() => void run('send_pc_sound', { room: room.id })}>
                    Send to {roomName(system.rooms, room.id)}
                  </Button>
                )}
                {busy && <Button onClick={() => void run('stop_pc_sound')}>Stop</Button>}
              </div>
            </section>
            <Loaded {...outputs}>{(list) => <Route status={value} outputs={list} system={system} />}</Loaded>
          </>
        )}
      </Loaded>
    </div>
  );
}
