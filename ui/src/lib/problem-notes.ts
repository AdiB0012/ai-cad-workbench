// What goes wrong in the window, kept in the app's error log for a problem
// report (NF-16): every command the core refuses, and every bug of the
// window's own code. The core takes out what is private (NF-13), and it
// never hears a command's arguments, which may hold a key or a message.
import type { Core, Failure } from './core/types';

/** The same text again within this time is left out, such as an error in every frame. */
const AGAIN_MS = 60_000;
/** How many notes a session keeps at most. */
const MOST_NOTES = 200;
/** How long a note may be; the core cuts it too. */
const MOST_CHARS = 4000;

function isFailure(value: unknown): value is Failure {
  return typeof value === 'object' && value !== null && 'code' in value && 'detail' in value;
}

/** What a thrown or logged value says: an error with its place in the code, a core failure with its code. */
export function saidBy(value: unknown): string {
  if (typeof value === 'string') return value;
  if (value instanceof Error) {
    const what = `${value.name}: ${value.message}`;
    // Chromium's stack starts with the message; WebKit's leaves it out.
    if (!value.stack) return what;
    return value.stack.startsWith(what) ? value.stack : `${what}\n${value.stack}`;
  }
  if (isFailure(value)) return `${String(value.code)}: ${String(value.detail)}`;
  try {
    return JSON.stringify(value) ?? String(value);
  } catch {
    return String(value);
  }
}

/**
 * `core`, whose refusals now go into the app's error log, and `note`, which
 * keeps an error of the window's own there.
 */
export function withNotes(core: Core, now: () => number = () => performance.now()): { core: Core; note: (text: string) => void } {
  const last = new Map<string, number>();
  let left = MOST_NOTES;

  function note(said: string): void {
    const text = said.slice(0, MOST_CHARS);
    const before = last.get(text);
    if (left === 0 || (before !== undefined && now() - before < AGAIN_MS)) return;
    last.set(text, now());
    left -= 1;
    // A note that fails is not noted: nobody is left to tell.
    core.invoke('problem_note', { text }).catch(() => {});
  }

  return {
    core: {
      invoke: (command, args) => {
        const sent = core.invoke(command, args);
        if (command !== 'problem_note') sent.catch((err: unknown) => note(`${command} failed: ${saidBy(err)}`));
        return sent;
      },
      listen: (event, handler) => core.listen(event, handler),
      mesh: (handle) => {
        const sent = core.mesh(handle);
        sent.catch((err: unknown) => note(saidBy(err)));
        return sent;
      },
      image: (file) => {
        const sent = core.image(file);
        sent.catch((err: unknown) => note(saidBy(err)));
        return sent;
      },
    },
    note,
  };
}

/** Notes every error nobody caught in `window`, and what its code logs as an error. */
export function noteErrorsOf(window: Pick<Window, 'addEventListener'>, console: Pick<Console, 'error'>, note: (text: string) => void): void {
  window.addEventListener('error', (event) => {
    note(event.error ? saidBy(event.error) : `${event.message} (${event.filename}:${event.lineno}:${event.colno})`);
  });
  window.addEventListener('unhandledrejection', (event) => note(`unhandled: ${saidBy(event.reason)}`));
  const say = console.error.bind(console);
  console.error = (...said: unknown[]) => {
    say(...said);
    note(said.map(saidBy).join(' '));
  };
}
