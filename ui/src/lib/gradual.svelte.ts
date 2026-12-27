// A long list that is drawn bit by bit (NF-05, NF-07): its first rows show
// at the next frame, and the others follow, a step after each frame. A car's
// findings would otherwise hold up the click that opens them.

/** The rows that show at once: about what the panel has room for. */
const FIRST = 10;
/** The rows of each step after them, drawn within a frame or two. */
const STEP = 20;

export class Gradual {
  /** How many rows to draw by now. */
  drawn = $state(FIRST);

  /** For use while a component is set up; `count` says how many rows there are. */
  constructor(count: () => number) {
    $effect(() => {
      if (this.drawn >= count()) return;
      let step: ReturnType<typeof setTimeout> | undefined;
      const frame = requestAnimationFrame(() => (step = setTimeout(() => (this.drawn += STEP))));
      return () => {
        cancelAnimationFrame(frame);
        clearTimeout(step);
      };
    });
  }

  /** Draws the rest with the next change of the page, for a row that has to be there now. */
  all(): void {
    this.drawn = Infinity;
  }
}
