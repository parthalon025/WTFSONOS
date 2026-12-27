// The mini player: one group, its track, play and volume.
import { IconButton } from '../components/controls';
import { Toasts } from '../components/feedback';
import { Art, GroupPicker, GroupVolume, PlayButton } from '../components/playback';
import type { System } from '../contract';
import { groupName, sourceLabel } from '../format';
import { useApp } from '../state';

function Player({ system }: { system: System }) {
  const { group, run } = useApp();
  if (!group) return <p className="muted">No speakers found.</p>;
  const name = groupName(group, system.rooms);
  const { track, source, actions } = group.playback;
  const room = group.coordinator;
  return (
    <>
      <div className="now">
        <Art art={track?.art} />
        <div className="titles">
          <span className="title">{track?.title ?? sourceLabel(source, system.rooms)}</span>
          <span className="sub">{track?.artist ?? name}</span>
        </div>
        {actions.previous && (
          <IconButton
            label="Previous track"
            icon="previous"
            onClick={() => void run('previous_track', { room })}
          />
        )}
        <PlayButton group={group} name={name} />
        {actions.next && (
          <IconButton label="Next track" icon="next" onClick={() => void run('next_track', { room })} />
        )}
      </div>
      <GroupVolume group={group} system={system} />
    </>
  );
}

export function Mini() {
  const { system, problem, loading, run } = useApp();
  return (
    <div className="mini">
      <header className="bar" data-tauri-drag-region>
        <h1 className="brand" data-tauri-drag-region>
          WTFS
        </h1>
        <GroupPicker />
        <IconButton
          label="Open the full window"
          icon="expand"
          onClick={() => void run('show_window', { window: 'main' })}
        />
        <IconButton
          label="Close the mini player"
          icon="close"
          onClick={() => void run('hide_window', { window: 'mini' })}
        />
      </header>
      <main className="body">
        {problem ? (
          <div role="alert">
            <p>{problem.message}</p>
            <p className="muted small">{problem.nextStep}</p>
          </div>
        ) : system ? (
          <Player system={system} />
        ) : (
          <p className="muted" role="status">
            {loading ? 'Looking for speakers…' : 'No speakers found.'}
          </p>
        )}
      </main>
      <Toasts />
    </div>
  );
}
