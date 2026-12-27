// Global hotkeys. All are off until the person sets them.
import { type KeyboardEvent, useState } from 'react';

import { Button } from '../components/controls';
import type { Hotkey, HotkeyAction, Settings } from '../contract';
import { useApp } from '../state';

const ACTIONS: Record<HotkeyAction, string> = {
  playPause: 'Play or pause',
  next: 'Next track',
  previous: 'Previous track',
  volumeUp: 'Volume up',
  volumeDown: 'Volume down',
  toggleMute: 'Mute or unmute',
  openFlyout: 'Open the flyout',
};

const NAMED_KEYS = new Set([
  'Space',
  'Enter',
  'Home',
  'End',
  'PageUp',
  'PageDown',
  'Insert',
  'Delete',
  'Backspace',
  'Minus',
  'Equal',
  'Comma',
  'Period',
  'Slash',
  'Semicolon',
  'Quote',
  'BracketLeft',
  'BracketRight',
  'Backslash',
  'Backquote',
]);

/** The Tauri accelerator for a key press, or null when it cannot be a global hotkey. */
export function accelerator(
  event: Pick<KeyboardEvent, 'code' | 'ctrlKey' | 'altKey' | 'shiftKey' | 'metaKey'>,
): string | null {
  const { code } = event;
  const functionKey = /^F\d{1,2}$/.test(code);
  const key =
    /^(?:Key|Digit)(.)$/.exec(code)?.[1] ??
    /^Arrow(\w+)$/.exec(code)?.[1] ??
    (functionKey || NAMED_KEYS.has(code) || /^Numpad\d$/.test(code) ? code : null);
  // Without Ctrl, Alt or the Windows key it would take the key away from every program.
  if (!key || !(event.ctrlKey || event.altKey || event.metaKey || functionKey)) return null;
  const held = [
    event.ctrlKey && 'Ctrl',
    event.altKey && 'Alt',
    event.shiftKey && 'Shift',
    event.metaKey && 'Super',
  ];
  return [...held.filter(Boolean), key].join('+');
}

export function Hotkeys({ settings }: { settings: Settings }) {
  const { run, say } = useApp();
  const [recording, setRecording] = useState<HotkeyAction | null>(null);
  const save = (hotkeys: Hotkey[]) =>
    void run('change_setting', { change: { setting: 'hotkeys', value: hotkeys } });

  const record = (action: HotkeyAction, event: KeyboardEvent) => {
    if (recording !== action) return;
    // Tab still moves on, so the keyboard is never trapped here.
    if (event.key === 'Tab') {
      setRecording(null);
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    if (event.key === 'Escape') {
      setRecording(null);
      return;
    }
    const keys = accelerator(event);
    if (!keys) return;
    const others = settings.hotkeys.filter((hotkey) => hotkey.action !== action && hotkey.keys !== keys);
    const taken = settings.hotkeys.find((hotkey) => hotkey.action !== action && hotkey.keys === keys);
    if (taken) say(`${keys} was moved from “${ACTIONS[taken.action]}”.`);
    save([...others, { action, keys }]);
    setRecording(null);
  };

  return (
    <div className="stack">
      <p className="muted">
        Hotkeys work in every program. Choose “Set”, then press the keys with Ctrl, Alt or the Windows key.
        Press Escape to cancel.
      </p>
      <ul className="list">
        {(Object.keys(ACTIONS) as HotkeyAction[]).map((action) => {
          const keys = settings.hotkeys.find((hotkey) => hotkey.action === action)?.keys;
          const name = ACTIONS[action];
          return (
            <li key={action} className="row">
              <span className="grow">{name}</span>
              {keys ? <kbd>{keys}</kbd> : <span className="muted small">Off</span>}
              <Button
                aria-label={recording === action ? `Press the keys for ${name}` : `Set keys for ${name}`}
                aria-pressed={recording === action}
                onClick={() => {
                  setRecording(recording === action ? null : action);
                }}
                onKeyDown={(event) => {
                  record(action, event);
                }}
                onBlur={() => {
                  setRecording(null);
                }}
              >
                {recording === action ? 'Press keys…' : 'Set'}
              </Button>
              <Button
                aria-label={`Clear keys for ${name}`}
                disabled={!keys}
                onClick={() => {
                  save(settings.hotkeys.filter((hotkey) => hotkey.action !== action));
                }}
              >
                Clear
              </Button>
            </li>
          );
        })}
      </ul>
    </div>
  );
}
