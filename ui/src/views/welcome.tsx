// The first steps: where the icon is, the rooms, and some music. Each can be skipped, and Settings
// shows them again.
import { useEffect, useId, useRef, useState } from 'react';

import logo from '../../../assets/logo/logo.webp';

import { Button, focusHeading } from '../components/controls';
import { Art, GroupPicker, GroupVolume, PlayButton } from '../components/playback';
import type { System } from '../contract';
import { groupName, sortRooms, sourceLabel } from '../format';
import { useApp } from '../state';
import { NoSpeakers, Searching, UpnpOff } from './status';

function FindIcon() {
  return (
    <div className="stack">
      <img className="logo" src={logo} alt="" />
      <h2>WTFSONOS lives beside the clock</h2>
      <p>Look for the WTFS icon there. Click it to open this window, and click elsewhere to close it.</p>
      <p>Not there? Click the small arrow beside the clock: new icons start behind it.</p>
      <p>To keep the icon in view, drag it from there onto the taskbar.</p>
    </div>
  );
}

function FindRooms() {
  const { system, problem, loading, settings } = useApp();
  if (problem?.kind === 'upnpDisabled') return <UpnpOff />;
  if (!system || system.rooms.length === 0) return loading ? <Searching /> : <NoSpeakers />;
  const count = system.rooms.length;
  return (
    <div className="stack">
      <h2>{count === 1 ? 'Your room is here' : `Your ${count} rooms are here`}</h2>
      <ul className="row" aria-label="Rooms found">
        {sortRooms(system.rooms, settings).map((room) => (
          <li key={room.id} className="tag">
            {room.name}
          </li>
        ))}
      </ul>
      <p className="muted">There is nothing to set up and no account.</p>
    </div>
  );
}

function PressPlay({ system }: { system: System | null }) {
  const { group } = useApp();
  if (!system || !group) {
    return (
      <div className="stack">
        <h2>Press play</h2>
        <p>As soon as your rooms are found, you can play music in them.</p>
      </div>
    );
  }
  const name = groupName(group, system.rooms);
  const { track, source, actions } = group.playback;
  const playable = source.kind !== 'none' && (actions.play || actions.pause || actions.stop);
  return (
    <div className="stack">
      <h2>Press play</h2>
      <GroupPicker />
      {playable ? (
        <>
          <div className="item">
            <Art art={track?.art} />
            <span className="titles">
              <span className="title">{track?.title ?? sourceLabel(source, system.rooms)}</span>
              <span className="sub">{name}</span>
            </span>
            <PlayButton group={group} name={name} primary />
          </div>
          <GroupVolume group={group} system={system} />
        </>
      ) : (
        <p>{name} has nothing to play yet. Finish here, then choose something under Music.</p>
      )}
      <p className="muted small">
        If you later play this PC’s sound on a speaker, Windows asks whether to let WTFSONOS on your network,
        because the speaker fetches the sound from this PC. Allow it on private networks. If you say no,
        everything else still works.
      </p>
    </div>
  );
}

/** Shown once after the app was removed with its settings kept, and then installed again. */
export function BackTogether() {
  const { show } = useApp();
  const heading = useId();
  const words = useId();
  const place = useRef<HTMLDivElement>(null);
  // There is one thing to do. A screen reader says the words above with its name.
  useEffect(() => {
    if (document.activeElement === document.body) place.current?.querySelector('button')?.focus();
  }, []);
  return (
    <div className="page back" ref={place}>
      <h2 id={heading}>Back together</h2>
      <p id={words}>Everything is just as you left it.</p>
      <div className="row">
        <Button
          tone="primary"
          aria-describedby={`${heading} ${words}`}
          onClick={() => {
            show('rooms');
          }}
        >
          Open
        </Button>
      </div>
    </div>
  );
}

const LAST = 2;

export function Welcome() {
  const { system, group, settings, run, show, selectRoom } = useApp();
  const [step, setStep] = useState(0);
  const page = useRef<HTMLDivElement>(null);
  // The button that leads on stays the same, so without this nobody would hear that the page changed.
  const lastStep = useRef(step);
  useEffect(() => {
    if (lastStep.current === step) return;
    lastStep.current = step;
    focusHeading(page.current);
  }, [step]);

  const finish = () => {
    if (settings?.welcomed === false) {
      void run('change_setting', { change: { setting: 'welcomed', value: true } });
    }
    show(step === LAST && group?.playback.source.kind === 'none' ? 'music' : 'rooms');
  };

  return (
    <div className="page" ref={page}>
      <p className="label">
        Step {step + 1} of {LAST + 1}
      </p>
      {step === 0 ? <FindIcon /> : step === 1 ? <FindRooms /> : <PressPlay system={system} />}
      <div className="row end">
        {step > 0 && (
          <Button
            onClick={() => {
              setStep(step - 1);
            }}
          >
            Back
          </Button>
        )}
        {step < LAST && <Button onClick={finish}>Skip</Button>}
        <Button
          tone="primary"
          onClick={() => {
            if (step === LAST) {
              finish();
              return;
            }
            // Pausing the only room that plays must not turn the page to another one.
            if (group) selectRoom(group.coordinator);
            setStep(step + 1);
          }}
        >
          {step === LAST ? 'Done' : 'Next'}
        </Button>
      </div>
    </div>
  );
}
