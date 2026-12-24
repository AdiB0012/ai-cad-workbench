// The timeline of the open project as the window holds it (F-213;
// architecture, "Timeline"). It is no slice: ten thousand entries would
// travel with every change. The history slice names its stamp, and while the
// History tab shows, the window asks for what changed since the one it has.
import type { HistoryEntry, HistoryPage } from './core';

/** A project's stamps share everything above this many: another number means another project. */
const PER_PROJECT = 2 ** 32;

export class Timeline {
  /** Oldest first. */
  entries = $state.raw<readonly HistoryEntry[]>([]);
  /** Whether the open project's entries are here; without them the tab says that it reads. */
  loaded = $state(false);
  /** The project's earlier sessions are still being read by the core. */
  reading = $state(false);
  /** How many lines of the logs could not be read. */
  broken = $state(0);

  private readonly read: (since: number | null) => Promise<HistoryPage>;
  private held: number | null = null;
  private wanted: number | null = null;
  private asking = false;

  constructor(read: (since: number | null) => Promise<HistoryPage>) {
    this.read = read;
  }

  /** Brings the entries to `stamp`, or to a later one, with one question at a time. */
  async follow(stamp: number): Promise<void> {
    if (this.held !== null && projectOf(this.held) !== projectOf(stamp)) this.clear();
    this.wanted = stamp;
    if (this.asking || this.held === stamp) return;
    this.asking = true;
    try {
      let asked: number;
      do {
        asked = this.wanted;
        this.take(await this.read(this.held));
      } while (this.wanted !== asked && this.wanted !== this.held);
    } catch (err) {
      console.error('history_read failed:', err);
    } finally {
      this.asking = false;
    }
  }

  private clear(): void {
    this.held = null;
    this.entries = [];
    this.loaded = false;
    this.reading = false;
    this.broken = 0;
  }

  private take(page: HistoryPage): void {
    // The project changed while the question was under way: the next one asks again.
    if (this.wanted !== null && projectOf(page.stamp) !== projectOf(this.wanted)) return;
    this.held = page.stamp;
    this.entries = page.whole ? page.entries : merged(this.entries, page.entries);
    this.loaded = true;
    this.reading = page.reading;
    this.broken = page.broken;
  }
}

function projectOf(stamp: number): number {
  return Math.floor(stamp / PER_PROJECT);
}

/** `entries` with those of `changed` in their place, by their ids. */
export function merged(entries: readonly HistoryEntry[], changed: readonly HistoryEntry[]): readonly HistoryEntry[] {
  if (changed.length === 0) return entries;
  const now = new Map(changed.map((entry) => [entry.id, entry]));
  const kept = entries.map((entry) => {
    const next = now.get(entry.id);
    now.delete(entry.id);
    return next ?? entry;
  });
  // The earlier sessions come after the entries of the open one.
  return now.size === 0 ? kept : [...kept, ...now.values()].sort((a, b) => a.id - b.id);
}
