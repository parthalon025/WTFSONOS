// A backend that lives in memory. It is used by tests, and by `npm run dev` in a browser.
import { type Backend, BackendError, type CommandName, type EventName } from '../backend';
import type { Commands, ErrorReport, Events } from '../bindings';
import { appCommands } from './app';
import { libraryCommands } from './library';
import { speakerCommands } from './speakers';
import { type Handlers, MockHousehold } from './state';

export interface MockBackend extends Backend {
  /** Every command so far, in order. */
  readonly calls: { command: CommandName; args: unknown }[];
  /** Makes a command fail until `heal` is called with the same name. */
  fail(command: CommandName, report: ErrorReport): void;
  heal(command: CommandName): void;
  /** Answers a command with something else, such as a promise that never settles. */
  stub<K extends CommandName>(
    command: K,
    reply: () => Commands[K]['result'] | Promise<Commands[K]['result']>,
  ): void;
  /** Sends an event, as the shell would. */
  emit<K extends EventName>(event: K, payload: Events[K]): void;
}

export function createMockBackend(): MockBackend {
  const listeners = new Map<EventName, Set<(payload: never) => void>>();
  const failures = new Map<CommandName, ErrorReport>();
  const calls: MockBackend['calls'] = [];
  const stubs = new Map<CommandName, () => unknown>();

  const emit: MockBackend['emit'] = (event, payload) => {
    for (const listener of listeners.get(event) ?? []) listener(payload as never);
  };
  const household = new MockHousehold(emit);
  const handlers: Handlers = {
    ...speakerCommands(household),
    ...libraryCommands(household),
    ...appCommands(household),
  };

  return {
    calls,
    emit,
    fail: (command, report) => void failures.set(command, report),
    heal: (command) => void failures.delete(command),
    stub: (command, reply) => void stubs.set(command, reply),

    async call<K extends CommandName>(command: K, ...rest: unknown[]) {
      const args = (rest[0] ?? {}) as Commands[K]['args'];
      calls.push({ command, args });
      // Answers later, as the real one does, so that loading states are exercised.
      await Promise.resolve();
      const report = failures.get(command);
      if (report) throw new BackendError(report);
      const stub = stubs.get(command);
      return stub ? (stub() as Commands[K]['result']) : handlers[command](args);
    },

    on(event, handler) {
      const set = listeners.get(event) ?? new Set();
      listeners.set(event, set.add(handler));
      return () => void set.delete(handler);
    },

    artUrl: () =>
      `data:image/svg+xml,${encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><rect width="1" height="1" opacity=".2"/></svg>')}`,
  };
}
