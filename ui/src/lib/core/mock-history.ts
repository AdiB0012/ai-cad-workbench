// The mock core's timeline (F-213): what `crates/acw-tools/src/timeline.rs`
// reads from the project's action logs, kept in memory by project folder.
import type { ChangeSource, HistoryEntry, HistoryPage, HistoryWhat, ParameterView, PartView, Touched } from './types';

/** What an earlier session of a project did, as {@link MockProject} tells it. */
export type PastEntry = HistoryWhat & {
  at: string;
  by?: ChangeSource;
  label?: string;
  parts?: Touched[];
  parameters?: string[];
  undone?: string;
  lost?: boolean;
};

/** The earlier sessions of a project, oldest first; `times` over, for a long life. */
export interface MockPast {
  entries: PastEntry[];
  times?: number;
}

interface Sized {
  parts: PartView[];
  parameters: ParameterView[];
}

interface Held {
  entry: HistoryEntry;
  stamp: number;
}

/** As in the core: the open session's ids start here, and each project's stamps at a multiple of the other. */
const OPEN_SESSION = 2 ** 40;
const PER_PROJECT = 2 ** 32;

/** What one step made of the model, as the core reads it from the calls. */
export function mockChanged(was: Sized, now: Sized): { parts: Touched[]; parameters: string[] } {
  const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
  const parameters = [...was.parameters, ...now.parameters]
    .map((p) => p.name)
    .filter((name, i, all) => all.indexOf(name) === i)
    .filter((name) => was.parameters.find((p) => p.name === name)?.expression !== now.parameters.find((p) => p.name === name)?.expression);
  const uses = (inputs: unknown) => {
    const text = JSON.stringify(inputs);
    return parameters.some((name) => new RegExp(`"expr":"[^"]*\\b${name}\\b`).test(text));
  };
  const parts = [...now.parts, ...was.parts.filter((p) => !now.parts.some((q) => q.id === p.id))].flatMap((part): Touched[] => {
    const before = was.parts.find((p) => p.id === part.id);
    const after = now.parts.find((p) => p.id === part.id);
    if (!before || !after) return [{ part: part.id, features: [] }];
    const of = (p: PartView, id: string) => {
      const f = p.features.find((one) => one.id === id);
      return f && [f.name, f.kind, f.suppressed, f.inputs, p.features.indexOf(f)];
    };
    const ids = [...after.features, ...before.features].map((f) => f.id).filter((id, i, all) => all.indexOf(id) === i);
    const features = ids.filter(
      (id) => !same(of(before, id), of(after, id)) || uses(after.features.find((f) => f.id === id)?.inputs ?? {}),
    );
    const whole = !same([before.name, before.made_for], [after.name, after.made_for]);
    return features.length > 0 || whole ? [{ part: part.id, features }] : [];
  });
  return { parts, parameters };
}

export class MockHistory {
  private readonly folders = new Map<string, HistoryEntry[]>();
  private folder: string | null = null;
  private past: Held[] = [];
  private entries: Held[] = [];
  /** Where the steps undo and redo reach are in `entries`, the next one last. */
  private back: Held[] = [];
  private forth: Held[] = [];
  private opened = 0;
  private count = 0;
  /** The earlier sessions are still being read, for a test. */
  private waiting = false;
  /** How many lines of the logs could not be read, for a test. */
  broken = 0;

  get stamp(): number {
    return this.folder === null ? 0 : this.opened * PER_PROJECT + this.count;
  }

  get reading(): boolean {
    return this.waiting;
  }

  /** The project in `folder` opens, with what its earlier sessions did; none with `null`. */
  open(folder: string | null, past: MockPast | undefined, at: string): void {
    if (this.folder !== null) this.folders.set(this.folder, this.closed());
    this.folder = folder;
    this.opened += 1;
    this.count = 0;
    this.entries = [];
    this.back = [];
    this.forth = [];
    const known = folder === null ? undefined : this.folders.get(folder);
    const told = known ?? Array.from({ length: past?.times ?? 1 }, () => past?.entries ?? []).flat().map((one) => entryOf(one, at));
    this.past = told.map((entry, id) => ({ entry: { ...entry, id }, stamp: this.stamp }));
  }

  /** What the open project's sessions did, for the next time it opens: undo reaches none of it any more. */
  private closed(): HistoryEntry[] {
    return [...this.past, ...this.entries].map(({ entry }) => ({ ...entry, step: null }));
  }

  private add(entry: Omit<PastEntry, 'kind'> & HistoryWhat, chat: string | null): Held {
    this.count += 1;
    const held = {
      entry: { ...entryOf(entry as PastEntry, entry.at), id: OPEN_SESSION + this.entries.length, chat },
      stamp: this.stamp,
    };
    this.entries.push(held);
    return held;
  }

  private touch(held: Held, change: Partial<Pick<HistoryEntry, 'step' | 'undone'>>): void {
    this.count += 1;
    held.entry = { ...held.entry, ...change };
    held.stamp = this.stamp;
  }

  /** A step of the undo history. */
  step(entry: PastEntry, chat: string | null = null): void {
    for (const gone of this.forth.splice(0)) this.touch(gone, { step: null });
    const held = this.add(entry, chat);
    held.entry = { ...held.entry, step: 'undo' };
    this.back.push(held);
  }

  /** A file that was written. */
  exported(entry: PastEntry): void {
    this.add(entry, null);
  }

  turn(from: 'undo' | 'redo', at: string): void {
    const [stack, onto] = from === 'undo' ? [this.back, this.forth] : [this.forth, this.back];
    const held = stack.pop();
    if (!held) return;
    onto.push(held);
    this.touch(held, from === 'undo' ? { step: 'redo', undone: at } : { step: 'undo', undone: null });
  }

  /** The newest step in place that `wanted` picks, for who set a value (F-208). */
  newest(wanted: (entry: HistoryEntry) => boolean): HistoryEntry | null {
    if (this.waiting) return null;
    const steps = [...this.past, ...this.entries].map(({ entry }) => entry);
    return steps.reverse().find((entry) => entry.kind === 'change' && entry.undone === null && !entry.lost && wanted(entry)) ?? null;
  }

  /** How many undos or redos reach the entry `id`, or `null`. */
  stepsTo(from: 'undo' | 'redo', id: number): number | null {
    const stack = from === 'undo' ? this.back : this.forth;
    const at = stack.findIndex((held) => held.entry.id === id);
    return at === -1 ? null : stack.length - at;
  }

  /** Keeps the earlier sessions back until the returned function is called. */
  hold(): () => void {
    this.waiting = true;
    return () => {
      this.waiting = false;
      this.count += 1;
      for (const held of this.past) held.stamp = this.stamp;
    };
  }

  page(since: number | null): HistoryPage {
    const whole = since === null || Math.floor(since / PER_PROJECT) !== this.opened || since > this.stamp;
    const all = this.waiting ? this.entries : [...this.past, ...this.entries];
    return {
      whole,
      stamp: this.stamp,
      reading: this.waiting,
      broken: this.broken,
      entries: all.filter((held) => whole || held.stamp > since).map((held) => structuredClone(held.entry)),
    };
  }
}

function entryOf(past: PastEntry, at: string): HistoryEntry {
  const { by = 'hand', label = '', parts = [], parameters = [], undone = null, lost = false, ...what } = past;
  return { ...what, id: 0, at: past.at || at, by, label, parts, parameters, step: null, undone, lost, chat: null };
}
