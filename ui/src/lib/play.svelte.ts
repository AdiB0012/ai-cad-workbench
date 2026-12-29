// Moves a joint back and forth in the view (F-113), or one that turns all the
// way round on and on, so that the user sees what it does and what it takes
// along. It only looks, as a drag of the slider does (F-111): nothing in the
// project moves. Whatever else moves the parts ends it, such as a hand on a
// slider or a finding that shows.
import type { View } from './view.svelte';

/** What goes back and forth. */
export interface Track {
  lowest: number;
  highest: number;
  /** It turns all the way round. */
  free: boolean;
  /** Where it is now. */
  at: number;
  /** Shows it at a position. */
  go: (to: number) => void;
  /**
   * What the core was asked for last and how far it got, or `null` before it
   * answered. The other joints of a loop may let it go less far than its own
   * range.
   */
  reached: () => { asked: number; got: number } | null;
}

/** From one end to the other, and once round, in ms. */
const THERE_MS = 2000;
const ROUND_MS = 4000;
/** A window that was not drawn for longer than this goes on from where it was. */
const LONGEST_MS = 100;
/** The core got as far as it was asked when it lacks no more than this share of the range. */
const SHORT = 0.002;

export class Player {
  /** What it moves, by the name `play` was given, or `null`. */
  what = $state<string | null>(null);
  private readonly view: View;
  private frame = 0;

  constructor(view: View) {
    this.view = view;
  }

  /** Moves `track` until it is stopped, in place of what it moved before. */
  play(what: string, track: Track): void {
    this.stop();
    this.what = what;
    const { view } = this;
    let { lowest, highest, at } = track;
    const span = highest - lowest;
    let way = at < highest ? 1 : -1;
    let last: number | null = null;
    let own = view.moved;
    const step = (now: number): void => {
      // Someone else moved the parts, or shows them otherwise.
      if (view.moved !== own || view.mode !== 'assemble') {
        this.stop();
        return;
      }
      const passed = Math.min(last === null ? 0 : now - last, LONGEST_MS);
      last = now;
      const short = track.free ? null : track.reached();
      if (short && Math.abs(short.asked - short.got) > span * SHORT) {
        if (short.asked > short.got) highest = Math.min(highest, short.got);
        else lowest = Math.max(lowest, short.got);
      }
      at += (way * span * passed) / (track.free ? ROUND_MS : THERE_MS);
      if (track.free) {
        if (at > highest) at -= span;
      } else if (at >= highest || at <= lowest) {
        way = at >= highest ? -1 : 1;
        at = Math.min(Math.max(at, lowest), highest);
      }
      track.go(at);
      own = view.moved;
      this.frame = requestAnimationFrame(step);
    };
    this.frame = requestAnimationFrame(step);
  }

  stop(): void {
    if (this.what === null) return;
    cancelAnimationFrame(this.frame);
    this.what = null;
  }
}
