// What every view shares: the speakers as last read, the settings, the chosen room and errors.
import {
  createContext,
  type ReactNode,
  use,
  useCallback,
  useEffect,
  useEffectEvent,
  useRef,
  useState,
} from 'react';

import {
  BackendError,
  type CommandArgs,
  type CommandName,
  type Commands,
  type ContentArea,
  type ErrorReport,
  type Group,
  type Room,
  type RoomId,
  type Settings,
  type System,
  useBackend,
} from './contract';
import { sortRooms } from './format';

export type ViewId =
  | 'rooms'
  | 'playing'
  | 'queue'
  | 'music'
  | 'sound'
  | 'alarms'
  | 'presets'
  | 'pc'
  | 'settings'
  | 'more'
  | 'welcome'
  | 'back';

/**
 * Commands that add, remove or replace something, and can take seconds. The same one again before
 * it ends is a second press of the button, not a second wish, unless something else was pressed in
 * between: the last press wins. Other commands, such as the next track, are meant as often as they
 * are pressed.
 */
const ONCE: ReadonlySet<CommandName> = new Set<CommandName>([
  'play_item',
  'play_share_link',
  'play_queue_position',
  'remove_from_queue',
  'move_in_queue',
  'clear_queue',
  'save_queue_as_playlist',
  'create_playlist',
  'add_to_playlist',
  'remove_from_playlist',
  'move_in_playlist',
  'add_favorite',
  'add_playing_to_favorites',
  'apply_preset',
]);

/** Runs a command and shows its error. Null means it failed. */
export type Run = <K extends CommandName>(
  command: K,
  ...args: CommandArgs<K>
) => Promise<{ value: Commands[K]['result'] } | null>;

export interface AppState {
  system: System | null;
  settings: Settings | null;
  /** Why the speakers are not answering. */
  problem: ErrorReport | null;
  /** True until the first full read has ended. */
  loading: boolean;
  /** True when no speaker was ever found on this PC. */
  firstRun: boolean;
  refresh: (command?: 'get_system' | 'discover') => Promise<void>;
  /** The room that views without their own choice act on. */
  room: Room | null;
  group: Group | null;
  selectRoom: (id: RoomId) => void;
  view: ViewId;
  show: (view: ViewId) => void;
  run: Run;
  failure: ErrorReport | null;
  /** A short confirmation of the last action, or that it takes longer. */
  said: string;
  say: (text: string) => void;
  dismiss: () => void;
  reloadSettings: () => void;
}

const AppContext = createContext<AppState | null>(null);

export function useApp(): AppState {
  const app = use(AppContext);
  if (!app) throw new Error('useApp needs an AppProvider around it');
  return app;
}

const ROOM_KEY = 'wtfs.room';
const SAID_MS = 5000;
/** After this time a command that still runs, or waits for another one, is said to. */
const SLOW_MS = 1000;

/**
 * The room a person picked in any window, until the app ends or the default room changes. Storage is
 * how the windows tell each other. It can be unavailable: this is a convenience only.
 */
function recall(): RoomId | null {
  try {
    return window.localStorage.getItem(ROOM_KEY);
  } catch {
    return null;
  }
}

function remember(room: RoomId | null): void {
  try {
    if (room === null) window.localStorage.removeItem(ROOM_KEY);
    else window.localStorage.setItem(ROOM_KEY, room);
  } catch {
    // The other windows keep their own room.
  }
}

function chooseRoom(system: System, settings: Settings | null, picked: RoomId | null): Room | null {
  const find = (id: RoomId | null | undefined) => system.rooms.find((room) => room.id === id);
  const playing = system.groups.find((group) => group.playback.state === 'playing');
  return (
    find(picked) ??
    find(settings?.defaultRoom) ??
    find(playing?.coordinator) ??
    sortRooms(system.rooms, settings).find((room) => !settings?.hiddenRooms.includes(room.id)) ??
    system.rooms[0] ??
    null
  );
}

/** `fresh` is set in the window that the app makes when it starts: there, no room is picked yet. */
export function AppProvider({ fresh = false, children }: { fresh?: boolean; children: ReactNode }) {
  const backend = useBackend();
  const [system, setSystem] = useState<System | null>(null);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [problem, setProblem] = useState<ErrorReport | null>(null);
  const [loading, setLoading] = useState(true);
  const [firstRun, setFirstRun] = useState(false);
  const [picked, setPicked] = useState(() => {
    if (fresh) remember(null);
    return recall();
  });
  const [view, show] = useState<ViewId>('rooms');
  const [failure, setFailure] = useState<ErrorReport | null>(null);
  const [said, say] = useState('');

  const read = useCallback(
    async (command: 'get_system' | 'discover') => {
      try {
        const next = await backend.call(command);
        setSystem(next);
        setProblem(null);
      } catch (reason) {
        setProblem(BackendError.from(reason).report);
      }
      setLoading(false);
    },
    [backend],
  );

  const refresh = useCallback(
    (command: 'get_system' | 'discover' = 'get_system') => {
      setLoading(true);
      return read(command);
    },
    [read],
  );

  const latest = useRef<{ key: string; outcome: unknown } | null>(null);
  const [slow, setSlow] = useState(0);
  const run = useCallback<Run>(
    <K extends CommandName>(command: K, ...args: CommandArgs<K>) => {
      type Outcome = ReturnType<typeof send>;
      const send = async () => {
        try {
          const value = await backend.call(command, ...args);
          setFailure(null);
          return { value };
        } catch (reason) {
          const { report } = BackendError.from(reason);
          setFailure(report);
          if (report.kind === 'upnpDisabled') setProblem(report);
          return null;
        }
      };
      if (!ONCE.has(command)) {
        latest.current = null;
        return send();
      }
      const key = JSON.stringify([command, ...args]);
      // The second press gets what the first one gives.
      if (latest.current?.key === key) return latest.current.outcome as Outcome;
      let shown = false;
      const timer = setTimeout(() => {
        shown = true;
        setSlow((count) => count + 1);
      }, SLOW_MS);
      const outcome: Outcome = send().finally(() => {
        clearTimeout(timer);
        if (shown) setSlow((count) => count - 1);
        if (latest.current?.outcome === outcome) latest.current = null;
      });
      latest.current = { key, outcome };
      return outcome;
    },
    [backend],
  );

  const reloadSettings = useCallback(() => {
    void run('get_settings').then((done) => {
      if (done) setSettings(done.value);
    });
  }, [run]);

  useEffect(() => {
    const stops = [
      backend.on('system-changed', (next) => {
        setSystem(next);
        setProblem(null);
      }),
      backend.on('connection-changed', (report) => {
        setProblem(report);
        if (!report) void read('get_system');
      }),
      backend.on('settings-changed', setSettings),
      backend.on('action-failed', setFailure),
      backend.on('navigate', show),
    ];
    void backend
      .call('get_settings')
      .then((loaded) => {
        setSettings(loaded);
        if (!loaded.welcomed) show('welcome');
        else if (loaded.cameBack) show('back');
      })
      .catch((reason: unknown) => {
        setFailure(BackendError.from(reason).report);
      });
    // The last known rooms first, so that the window is useful at once.
    void backend
      .call('get_cached_system')
      .then((cached) => {
        setFirstRun(cached === null);
        setSystem((current) => current ?? cached);
      })
      .catch(() => {
        setFirstRun(true);
      })
      .then(() => read('get_system'));
    return () => {
      for (const stop of stops) stop();
    };
  }, [backend, read]);

  // Another window of the app chose a room.
  useEffect(() => {
    const follow = () => {
      setPicked(recall());
    };
    window.addEventListener('storage', follow);
    return () => {
      window.removeEventListener('storage', follow);
    };
  }, []);

  // A new default room is a new wish. It wins over a room picked before.
  const defaultRoom = settings?.defaultRoom;
  const [lastDefault, setLastDefault] = useState(defaultRoom);
  if (defaultRoom !== lastDefault) {
    setLastDefault(defaultRoom);
    if (lastDefault !== undefined) setPicked(null);
  }
  useEffect(() => {
    if (picked === null) remember(null);
  }, [picked]);

  // Another window ended the first steps.
  const welcomed = settings?.welcomed;
  const [wasWelcomed, setWasWelcomed] = useState(welcomed);
  if (welcomed !== wasWelcomed) {
    setWasWelcomed(welcomed);
    if (wasWelcomed === false && welcomed && view === 'welcome') show('rooms');
  }

  // Another window closed "Back together".
  const cameBack = settings?.cameBack;
  const [hadComeBack, setHadComeBack] = useState(cameBack);
  if (cameBack !== hadComeBack) {
    setHadComeBack(cameBack);
    if (hadComeBack && cameBack === false && view === 'back') show('rooms');
  }

  const theme = settings?.theme;
  useEffect(() => {
    const root = document.documentElement;
    if (theme === 'light' || theme === 'dark') root.dataset['theme'] = theme;
    else delete root.dataset['theme'];
  }, [theme]);

  useEffect(() => {
    if (!said) return;
    const timer = setTimeout(() => {
      say('');
    }, SAID_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [said]);

  const room = system ? chooseRoom(system, settings, picked) : null;
  const group = room ? (system?.groups.find((each) => each.members.includes(room.id)) ?? null) : null;

  const app: AppState = {
    system,
    settings,
    problem,
    loading,
    firstRun,
    refresh,
    room,
    group,
    selectRoom: (id) => {
      setPicked(id);
      remember(id);
    },
    view,
    show,
    run,
    failure,
    said: said || (slow > 0 ? 'Still working on it…' : ''),
    say,
    dismiss: () => {
      setFailure(null);
      say('');
    },
    reloadSettings,
  };

  return <AppContext value={app}>{children}</AppContext>;
}

/**
 * Loads something for a view, and again when one of `areas` changes. `key` names what is loaded:
 * when it changes, the old data is dropped.
 */
export function useLoad<T>(key: string, load: () => Promise<T>, areas: readonly ContentArea[] = []) {
  const backend = useBackend();
  const [state, setState] = useState<{ key: string; data: T | null; error: ErrorReport | null }>({
    key,
    data: null,
    error: null,
  });
  const [version, setVersion] = useState(0);
  const start = useEffectEvent(load);

  useEffect(() => {
    let live = true;
    start().then(
      (data) => {
        if (live) setState({ key, data, error: null });
      },
      (reason: unknown) => {
        const { report } = BackendError.from(reason);
        if (live) setState((old) => ({ key, data: old.key === key ? old.data : null, error: report }));
      },
    );
    return () => {
      live = false;
    };
  }, [key, version]);

  const reload = useCallback(() => {
    setVersion((old) => old + 1);
  }, []);

  const changed = useEffectEvent((area: ContentArea) => {
    if (areas.includes(area)) reload();
  });
  useEffect(
    () =>
      backend.on('content-changed', ({ area }) => {
        changed(area);
      }),
    [backend],
  );

  const current = state.key === key;
  return { data: current ? state.data : null, error: current ? state.error : null, reload };
}
