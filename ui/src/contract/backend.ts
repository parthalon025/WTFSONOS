import type { ArtId, Commands, ErrorReport, Events } from './bindings';

export type CommandName = keyof Commands;
export type EventName = keyof Events;

/** Commands without arguments are called with the name only. */
export type CommandArgs<K extends CommandName> =
  Commands[K]['args'] extends Record<string, never> ? [] : [args: Commands[K]['args']];

/** Everything the interface may ask for. There is one for the app and one for tests and design work. */
export interface Backend {
  /** Runs a command. Rejects with a `BackendError`. */
  call<K extends CommandName>(command: K, ...args: CommandArgs<K>): Promise<Commands[K]['result']>;
  /** Listens to an event. Returns a function that stops listening. */
  on<K extends EventName>(event: K, handler: (payload: Events[K]) => void): () => void;
  /** An address an <img> can load. */
  artUrl(art: ArtId): string;
}

/** A failed command. `message` says what happened and `report.nextStep` what to do. */
export class BackendError extends Error {
  override readonly name = 'BackendError';

  constructor(readonly report: ErrorReport) {
    super(report.message);
  }

  /** Accepts whatever a rejected command carried. */
  static from(value: unknown): BackendError {
    if (value instanceof BackendError) return value;
    if (typeof value === 'object' && value !== null && 'kind' in value && 'nextStep' in value) {
      return new BackendError(value as ErrorReport);
    }
    return new BackendError({
      kind: 'system',
      message: `WTFSONOS could not run that command (${String(value)}).`,
      nextStep: 'Try again. If it keeps happening, restart WTFSONOS.',
    });
  }
}
