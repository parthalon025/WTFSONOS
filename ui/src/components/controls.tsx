// Form controls: buttons, switches, choices, sliders and the volume row.
import {
  type ButtonHTMLAttributes,
  type CSSProperties,
  type KeyboardEvent,
  type ReactNode,
  useEffect,
  useEffectEvent,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from 'react';

import { Icon, type IconName } from './Icon';

type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & {
  tone?: 'primary' | 'quiet';
  icon?: IconName;
};

export function Button({ tone, icon, className, children, ...rest }: ButtonProps) {
  const classes = ['button', tone, className].filter(Boolean).join(' ');
  return (
    <button type="button" className={classes} {...rest}>
      {icon && <Icon name={icon} />}
      {children}
    </button>
  );
}

/** A button that shows only an icon. `label` is its name for screen readers and its tooltip. */
export function IconButton({ label, icon, ...rest }: ButtonProps & { label: string; icon: IconName }) {
  return <Button tone="quiet" aria-label={label} title={label} {...rest} className="icon-only" icon={icon} />;
}

export function Switch({
  label,
  checked,
  disabled,
  onChange,
}: {
  label: ReactNode;
  checked: boolean;
  disabled?: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <label className="switch">
      <span>{label}</span>
      <input
        type="checkbox"
        role="switch"
        checked={checked}
        disabled={disabled}
        onChange={(event) => {
          onChange(event.target.checked);
        }}
      />
    </label>
  );
}

export function Check({
  label,
  checked,
  disabled,
  onChange,
}: {
  label: ReactNode;
  checked: boolean;
  disabled?: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <label className="check">
      <input
        type="checkbox"
        checked={checked}
        disabled={disabled}
        onChange={(event) => {
          onChange(event.target.checked);
        }}
      />
      <span>{label}</span>
    </label>
  );
}

export function Segments<T extends string | number>({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: T | null;
  options: readonly (readonly [T, string])[];
  onChange: (value: T) => void;
}) {
  const name = useId();
  return (
    <fieldset className="segments">
      <legend>{label}</legend>
      <div>
        {options.map(([option, text]) => (
          <label key={option}>
            <input
              type="radio"
              name={name}
              checked={option === value}
              onChange={() => {
                onChange(option);
              }}
            />
            <span>{text}</span>
          </label>
        ))}
      </div>
    </fieldset>
  );
}

export function Select<T extends string>({
  label,
  value,
  options,
  onChange,
  hideLabel,
  className,
}: {
  label: string;
  value: T;
  options: readonly (readonly [T, string])[];
  onChange: (value: T) => void;
  hideLabel?: boolean;
  className?: string;
}) {
  return (
    <label className={className ? `field ${className}` : 'field'}>
      <span className={hideLabel ? 'visually-hidden' : 'label'}>{label}</span>
      <select
        className="input"
        value={value}
        onChange={(event) => {
          onChange(event.target.value as T);
        }}
      >
        {options.map(([option, text]) => (
          <option key={option} value={option}>
            {text}
          </option>
        ))}
      </select>
    </label>
  );
}

export function TextField({
  label,
  value,
  onChange,
  type = 'text',
  placeholder,
  required = true,
  maxLength,
  className,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  type?: 'text' | 'url' | 'search' | 'time';
  placeholder?: string;
  required?: boolean;
  maxLength?: number;
  className?: string;
}) {
  return (
    <label className={className ? `field ${className}` : 'field'}>
      <span className="label">{label}</span>
      <input
        className="input"
        type={type}
        value={value}
        placeholder={placeholder}
        required={required}
        maxLength={maxLength}
        onChange={(event) => {
          onChange(event.target.value);
        }}
      />
    </label>
  );
}

/**
 * Keeps the keyboard in a list while its rows are edited: after the edit, focus goes to the same
 * button of the row, wherever it is now. `version` changes when the edited list is there. The rows
 * are the children of `list`, and their buttons have a `data-action`.
 */
export function useRowFocus<T extends HTMLElement>(version: string | number) {
  const list = useRef<T>(null);
  const wanted = useRef<{ row: number; action: string } | null>(null);
  useLayoutEffect(() => {
    const target = wanted.current;
    const rows = list.current?.children;
    if (!target || !rows) return;
    wanted.current = null;
    const row = rows[Math.min(target.row, rows.length - 1)];
    const usable = [...(row?.querySelectorAll<HTMLButtonElement>('[data-action]:enabled') ?? [])];
    const find = (action?: string) => usable.find((button) => button.dataset['action'] === action);
    // At the end of the list the other direction is what is left.
    const other = { up: 'down', down: 'up' }[target.action];
    (find(target.action) ?? find(other) ?? usable[0])?.focus();
  }, [version]);
  /** Call it before the edit. Null forgets it, when the edit was refused. */
  const focusAfter = (target: { row: number; action: string } | null) => {
    wanted.current = target;
  };
  return { list, focusAfter };
}

/**
 * For a form that opens above or below the button that opened it: brings it into view with the
 * keyboard in its first field, and goes back to that button when it closes.
 */
export function useFormFocus() {
  const form = useRef<HTMLFormElement>(null);
  useLayoutEffect(() => {
    const element = form.current;
    if (!element) return;
    const opener = document.activeElement;
    element.querySelector<HTMLElement>('input, select, textarea')?.focus({ preventScroll: true });
    // jsdom has no layout.
    if ('scrollIntoView' in element) element.scrollIntoView({ block: 'start' });
    return () => {
      const now = document.activeElement;
      // Not when a person has gone on to something else, such as another row.
      const here = now === document.body || element.contains(now);
      if (here && opener instanceof HTMLElement) opener.focus();
    };
  }, []);
  return form;
}

/** Moves the keyboard and screen readers to the heading of what has just come in place of the rest. */
export function focusHeading(place: HTMLElement | null) {
  const heading = place?.querySelector('h2');
  if (!heading) return;
  heading.tabIndex = -1;
  heading.focus();
}

/** How far a wheel turns before it counts as one step. */
const WHEEL_NOTCH = 40;
/** How long the page must rest before the wheel over a slider means the slider. */
const SCROLL_SETTLES_MS = 400;

/** When a page last scrolled, so that a slider passing under the pointer keeps its value. */
let scrolledAt = -SCROLL_SETTLES_MS;
document.addEventListener(
  'scroll',
  () => {
    scrolledAt = performance.now();
  },
  { capture: true, passive: true },
);

export interface SliderProps {
  /** The name for screen readers. */
  label: string;
  value: number;
  min?: number;
  max?: number;
  wheelStep?: number;
  disabled?: boolean;
  format?: (value: number) => string;
  /** Called when a person takes hold of the slider. */
  onStart?: () => void;
  /** Resolve to null when the change was refused. */
  onSet: (value: number) => Promise<unknown>;
  /** A change by single steps. Without it, the wheel and the buttons call `onSet`. */
  onStep?: (delta: number) => Promise<unknown>;
  /** Shows minus and plus buttons that move by this much. */
  step?: number;
}

export function Slider({
  label,
  value,
  min = 0,
  max = 100,
  wheelStep = 1,
  disabled,
  format = String,
  onStart,
  onSet,
  onStep,
  step,
}: SliderProps) {
  const [draft, setDraft] = useState<{ level: number; from: number } | null>(null);
  const [dragging, setDragging] = useState(false);
  // The speaker's value wins as soon as it moves, except under the person's finger. The draft is then
  // dropped, so that it cannot come back if the value later returns to where it started.
  if (draft && !dragging && draft.from !== value) setDraft(null);
  const shown = draft && (dragging || draft.from === value) ? draft.level : value;
  const queue = useRef<{ next: number | null; busy: boolean }>({ next: null, busy: false });
  const track = useRef<HTMLDivElement>(null);
  const turned = useRef(0);

  // Sends one change at a time and keeps only the newest of those that wait.
  const set = async (level: number) => {
    const next = Math.min(max, Math.max(min, level));
    setDraft({ level: next, from: value });
    const waiting = queue.current;
    waiting.next = next;
    if (waiting.busy) return;
    waiting.busy = true;
    while (waiting.next !== null) {
      const sending: number = waiting.next;
      waiting.next = null;
      if ((await onSet(sending)) === null) setDraft(null);
    }
    waiting.busy = false;
  };

  const nudge = (delta: number) => {
    onStart?.();
    if (onStep) {
      setDraft(null);
      void onStep(delta);
    } else {
      void set(shown + delta);
    }
  };

  const wheel = useEffectEvent((event: WheelEvent) => {
    if (disabled) return;
    if (performance.now() - scrolledAt < SCROLL_SETTLES_MS) {
      // Part of the same turn of the wheel, also once the page has reached its end.
      scrolledAt = performance.now();
      turned.current = 0;
      return;
    }
    event.preventDefault();
    turned.current -= event.deltaY;
    if (Math.abs(turned.current) < WHEEL_NOTCH) return;
    nudge(turned.current > 0 ? wheelStep : -wheelStep);
    turned.current = 0;
  });

  useEffect(() => {
    const element = track.current;
    const listen = (event: WheelEvent) => {
      wheel(event);
    };
    // Not passive, so that turning the wheel over a slider does not also scroll the page.
    element?.addEventListener('wheel', listen, { passive: false });
    return () => element?.removeEventListener('wheel', listen);
  }, []);

  /** The arrow keys of a volume move by the step from the settings, as the wheel does. */
  const press = (event: KeyboardEvent<HTMLInputElement>) => {
    const direction = { ArrowRight: 1, ArrowUp: 1, ArrowLeft: -1, ArrowDown: -1 }[event.key];
    if (step === undefined || direction === undefined) return;
    event.preventDefault();
    nudge(direction * wheelStep);
  };

  const fill = ((shown - min) / (max - min)) * 100;
  const letGo = () => {
    setDragging(false);
  };

  return (
    <div className="slider" ref={track}>
      {step !== undefined && (
        <IconButton
          label={`${label}: down`}
          icon="minus"
          disabled={disabled}
          onClick={() => {
            nudge(-step);
          }}
        />
      )}
      <input
        className="range"
        type="range"
        aria-label={label}
        aria-valuetext={format(shown)}
        min={min}
        max={max}
        value={shown}
        disabled={disabled}
        style={{ '--fill': `${fill}%` } as CSSProperties}
        onFocus={onStart}
        onPointerDown={() => {
          onStart?.();
          setDragging(true);
        }}
        onPointerUp={letGo}
        onPointerCancel={letGo}
        onBlur={letGo}
        onKeyDown={press}
        onChange={(event) => {
          void set(Number(event.target.value));
        }}
      />
      {step !== undefined && (
        <IconButton
          label={`${label}: up`}
          icon="plus"
          disabled={disabled}
          onClick={() => {
            nudge(step);
          }}
        />
      )}
      <output className="mono" aria-hidden="true">
        {format(shown)}
      </output>
    </div>
  );
}

/** A slider with its visible label above it. */
export function Setting(props: SliderProps) {
  return (
    <div className="setting">
      <span className="label" aria-hidden="true">
        {props.label}
      </span>
      <Slider {...props} />
    </div>
  );
}

/** Mute button and volume slider for a room or a group. */
export function Volume({
  name,
  muted,
  onMute,
  ...slider
}: Omit<SliderProps, 'label'> & { name: string; muted: boolean; onMute: (muted: boolean) => void }) {
  return (
    <div className="row">
      <IconButton
        label={`Mute ${name}`}
        icon={muted ? 'muted' : 'volume'}
        aria-pressed={muted}
        onClick={() => {
          onMute(!muted);
        }}
      />
      <div className="grow">
        <Slider label={`Volume, ${name}`} {...slider} />
      </div>
    </div>
  );
}
