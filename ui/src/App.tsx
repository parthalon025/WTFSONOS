import { useEffect, useState } from 'react';

import './App.css';
import { BackendError, type Group, type System, useBackend } from './contract';

/** A first screen that proves the contract end to end. Lane ui replaces it. */
export function App() {
  const backend = useBackend();
  const [system, setSystem] = useState<System | null>(null);
  const [error, setError] = useState<BackendError | null>(null);

  useEffect(() => {
    const showError = (reason: unknown) => {
      setError(BackendError.from(reason));
    };
    const stop = backend.on('system-changed', setSystem);
    backend.call('get_system').then(setSystem, showError);
    return stop;
  }, [backend]);

  const toggle = (group: Group) => {
    const command = group.playback.state === 'playing' ? 'pause' : 'play';
    backend.call(command, { room: group.coordinator }).then(
      () => {
        setError(null);
      },
      (reason: unknown) => {
        setError(BackendError.from(reason));
      },
    );
  };

  return (
    <main className="app">
      <h1>Rooms</h1>
      {error && (
        <p role="alert">
          {error.message} {error.report.nextStep}
        </p>
      )}
      {!system && !error && <p role="status">Looking for speakers…</p>}
      <ul className="rooms">
        {system?.groups.map((group) => {
          const names = group.members
            .map((id) => system.rooms.find((room) => room.id === id)?.name)
            .join(' + ');
          const { state, track, actions } = group.playback;
          return (
            <li key={group.id}>
              <span className="name">{names}</span>
              <span className="playing">{track?.title ?? 'Nothing playing'}</span>
              {actions.play && (
                <button
                  type="button"
                  onClick={() => {
                    toggle(group);
                  }}
                >
                  {state === 'playing' ? `Pause ${names}` : `Play ${names}`}
                </button>
              )}
            </li>
          );
        })}
      </ul>
    </main>
  );
}
