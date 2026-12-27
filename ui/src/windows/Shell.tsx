// The flyout and the full window: the same views in two frames.
import { useEffect, useRef } from 'react';

import { Button, IconButton } from '../components/controls';
import { Notice, Toasts } from '../components/feedback';
import { Icon, type IconName } from '../components/Icon';
import { Art, GroupPicker, GroupVolume, PlayButton } from '../components/playback';
import type { AppWindow, ErrorReport, System } from '../contract';
import { groupName, sourceLabel } from '../format';
import { useApp, type ViewId } from '../state';
import { Alarms } from '../views/alarms';
import { Music } from '../views/music';
import { PcSound, usePcAudio } from '../views/pcSound';
import { Playing } from '../views/playing';
import { Presets } from '../views/presets';
import { Queue } from '../views/queue';
import { Rooms } from '../views/rooms';
import { Settings } from '../views/settings';
import { Sound } from '../views/sound';
import { NoSpeakers, Searching, UpnpOff } from '../views/status';
import { BackTogether, Welcome } from '../views/welcome';

const VIEWS: Record<Exclude<ViewId, 'more' | 'welcome' | 'back'>, [string, IconName]> = {
  rooms: ['Rooms', 'rooms'],
  playing: ['Now playing', 'playing'],
  queue: ['Queue', 'queue'],
  music: ['Music', 'music'],
  sound: ['Sound', 'sound'],
  alarms: ['Alarms', 'alarm'],
  presets: ['Presets', 'presets'],
  pc: ['PC sound', 'pc'],
  settings: ['Settings', 'settings'],
};

/** The flyout has room for these. The rest are under More. */
const FLYOUT_TABS: [ViewId, string, IconName][] = [
  ['rooms', 'Rooms', 'rooms'],
  ['playing', 'Playing', 'playing'],
  ['queue', 'Queue', 'queue'],
  ['music', 'Music', 'music'],
  ['more', 'More', 'menu'],
];
const UNDER_MORE = ['sound', 'alarms', 'presets', 'pc', 'settings'] as const;

function Nav({ flyout }: { flyout: boolean }) {
  const { view, show } = useApp();
  const items = flyout
    ? FLYOUT_TABS
    : Object.entries(VIEWS).map(([id, [label, icon]]) => [id as ViewId, label, icon] as const);
  const underMore = view === 'more' || (UNDER_MORE as readonly ViewId[]).includes(view);
  const current = flyout && underMore ? 'more' : view;
  return (
    <nav className="nav" aria-label="Views">
      {items.map(([id, label, icon]) => (
        <button
          key={id}
          type="button"
          aria-current={id === current ? 'page' : undefined}
          onClick={() => {
            show(id);
          }}
        >
          <Icon name={icon} />
          {label}
        </button>
      ))}
    </nav>
  );
}

function More() {
  const { show } = useApp();
  return (
    <div className="page">
      <h2>More</h2>
      <ul className="stack menu">
        {UNDER_MORE.map((id) => (
          <li key={id} className="stack">
            <Button
              icon={VIEWS[id][1]}
              onClick={() => {
                show(id);
              }}
            >
              {VIEWS[id][0]}
            </Button>
          </li>
        ))}
      </ul>
    </div>
  );
}

function TopBar({ window: kind }: { window: AppWindow }) {
  const { run, show } = useApp();
  const pc = usePcAudio().data?.state.kind;
  return (
    <header className="bar">
      <h1 className="brand">WTFS</h1>
      <GroupPicker />
      {(pc === 'streaming' || pc === 'starting') && (
        <IconButton
          label="PC sound is playing"
          icon="pc"
          onClick={() => {
            show('pc');
          }}
        />
      )}
      <IconButton
        label="Mini player"
        icon="mini"
        onClick={() => void run('show_window', { window: 'mini' })}
      />
      {kind === 'flyout' && (
        <IconButton
          label="Open the full window"
          icon="expand"
          onClick={() => void run('show_window', { window: 'main' })}
        />
      )}
    </header>
  );
}

/** What the chosen group plays, at the foot of the views that do not show it. */
function PlayerBar({ system }: { system: System }) {
  const { group, show } = useApp();
  if (!group || group.playback.source.kind === 'none') return null;
  const name = groupName(group, system.rooms);
  const { track, source } = group.playback;
  const title = track?.title ?? sourceLabel(source, system.rooms);
  return (
    <aside className="player" aria-label="Player">
      <Art art={track?.art} />
      <button
        type="button"
        className="titles open"
        onClick={() => {
          show('playing');
        }}
      >
        <span className="title">{title}</span>
        <span className="sub">{[track?.artist, name].filter(Boolean).join(' · ')}</span>
      </button>
      <PlayButton group={group} name={name} />
      <GroupVolume group={group} system={system} />
    </aside>
  );
}

const OFFLINE: ErrorReport = {
  kind: 'unreachable',
  message: 'The speakers are not answering.',
  nextStep: 'Check your network, then try again.',
};

function View() {
  const { system, problem, loading, view, refresh } = useApp();

  // These work without a speaker, and lead to the help when there is none.
  if (view === 'settings') return <Settings system={system} />;
  if (view === 'more') return <More />;
  if (view === 'welcome') return <Welcome />;
  if (view === 'back') return <BackTogether />;
  if (problem?.kind === 'upnpDisabled') return <UpnpOff />;
  if (!system && loading) return <Searching />;
  if (!system || system.rooms.length === 0) return loading ? <Searching /> : <NoSpeakers />;

  return (
    <>
      {(problem !== null || system.stale) && (
        <div className="page banner">
          {problem && (
            <Notice report={problem.kind === 'unreachable' ? OFFLINE : problem} title="Offline">
              <Button disabled={loading} onClick={() => void refresh('discover')}>
                Try again
              </Button>
            </Notice>
          )}
          {system.stale && (
            <p className="muted small" role="status">
              {loading ? 'Showing the last known rooms. Updating…' : 'Showing the last known rooms.'}
            </p>
          )}
        </div>
      )}
      {view === 'rooms' && <Rooms system={system} />}
      {view === 'playing' && <Playing system={system} />}
      {view === 'queue' && <Queue system={system} />}
      {view === 'music' && <Music />}
      {view === 'sound' && <Sound system={system} />}
      {view === 'alarms' && <Alarms system={system} />}
      {view === 'presets' && <Presets system={system} />}
      {view === 'pc' && <PcSound system={system} />}
    </>
  );
}

export function Shell({ window: kind }: { window: 'flyout' | 'main' }) {
  const { system, view, run, problem } = useApp();
  const flyout = kind === 'flyout';
  const content = useRef<HTMLElement>(null);

  // A new view starts at its top. When the button that opened it is gone with the old view, the
  // keyboard goes on from the heading of the new one.
  const lastView = useRef(view);
  useEffect(() => {
    if (lastView.current === view) return;
    // Leaving it by any way is enough: it is not shown again.
    if (lastView.current === 'back') {
      void run('change_setting', { change: { setting: 'cameBack', value: false } });
    }
    lastView.current = view;
    if (!content.current) return;
    content.current.scrollTop = 0;
    const heading = content.current.querySelector('h2');
    if (!heading || document.activeElement !== document.body) return;
    heading.tabIndex = -1;
    heading.focus();
  }, [view, run]);

  useEffect(() => {
    if (!flyout) return;
    const hide = (event: KeyboardEvent) => {
      // In a field with a word in it, Escape first clears the word.
      const { target } = event;
      if (target instanceof HTMLInputElement && target.type === 'search' && target.value !== '') return;
      if (event.key === 'Escape' && !event.defaultPrevented) void run('hide_window', { window: 'flyout' });
    };
    document.addEventListener('keydown', hide);
    return () => {
      document.removeEventListener('keydown', hide);
    };
  }, [flyout, run]);

  // Rooms and Now playing show the same controls themselves.
  const showsThem = view === 'playing' || view === 'rooms' || view === 'welcome' || view === 'back';
  const player = system && problem?.kind !== 'upnpDisabled' && !showsThem;

  return (
    <div className={`app ${kind}`}>
      <TopBar window={kind} />
      {!flyout && <Nav flyout={false} />}
      <main className="content" ref={content}>
        <View />
      </main>
      {player && <PlayerBar system={system} />}
      {flyout && <Nav flyout />}
      <Toasts />
    </div>
  );
}
