// The cards that explain a row of buttons: the tools of a bar and the ways
// the assistant works (docs/architecture.md, "Tool bars"). Resting on a
// button, or reaching it with Tab, shows its card. A button that cannot be
// used now can be reached too, since its card says why.
import { on } from 'svelte/events';

/** How long the pointer rests on a button before its card shows. */
const REST = 400;
/** How long a card stays once the pointer left, so that it can go on to the card or to the next button. */
const LINGER = 150;

/** Where a card stands: the middle of its button, and the edges of the row, in the window. */
export interface CardPlace {
  middle: number;
  top: number;
  bottom: number;
}

type By = 'pointer' | 'keyboard';
type On<E extends Event> = E & { currentTarget: HTMLElement };

export class HoverCards<K> {
  /** The card that shows: whose, where, and what brought it. */
  shown = $state.raw<{ key: K; at: CardPlace; by: By } | null>(null);
  #timer: ReturnType<typeof setTimeout> | undefined;
  /** Whether Tab moves the focus now. A dialog that closes gives it back to a button too, which asks for no card. */
  #tabbing = false;
  /** The row, which the card stands beside, so that in a narrow window it hides none of its lines. */
  readonly #row: () => HTMLElement | undefined;

  constructor(row: () => HTMLElement | undefined) {
    this.#row = row;
  }

  show(key: K, button: HTMLElement, by: By): void {
    clearTimeout(this.#timer);
    const { left, width } = button.getBoundingClientRect();
    const { top, bottom } = (this.#row() ?? button).getBoundingClientRect();
    this.shown = { key, at: { middle: left + width / 2, top, bottom }, by };
  }

  readonly hide = (): void => {
    clearTimeout(this.#timer);
    this.shown = null;
  };

  /** The pointer reached the card itself. */
  readonly stay = (): void => clearTimeout(this.#timer);

  readonly leave = (): void => {
    clearTimeout(this.#timer);
    if (this.shown?.by === 'pointer') this.#timer = setTimeout(this.hide, LINGER);
  };

  enter(key: K, event: On<PointerEvent>): void {
    if (event.pointerType === 'touch') return;
    const button = event.currentTarget;
    clearTimeout(this.#timer);
    // From one button to the next there is nothing to wait for.
    if (this.shown) this.show(key, button, 'pointer');
    else this.#timer = setTimeout(() => this.show(key, button, 'pointer'), REST);
  }

  focus(key: K, event: On<FocusEvent>): void {
    if (this.#tabbing) this.show(key, event.currentTarget, 'keyboard');
  }

  /** A click on a button that cannot be used now: its card says why. */
  refuse(key: K, event: On<MouseEvent>): void {
    // Enter and Space click too, without a pointer to count the clicks of.
    if (this.shown?.key !== key) this.show(key, event.currentTarget, event.detail === 0 ? 'keyboard' : 'pointer');
  }

  /** Listens for the keys that bring a card or take it away, while the row is there. */
  readonly attach = (): (() => void) => {
    const offs = [
      on(document, 'keydown', (event) => this.#keydown(event), { capture: true }),
      on(document, 'keyup', () => (this.#tabbing = false), { capture: true }),
      on(window, 'resize', this.hide),
    ];
    return () => {
      offs.forEach((off) => off());
      clearTimeout(this.#timer);
    };
  };

  // Escape takes the card away. When the keyboard brought it, the key is for
  // the card alone; else it also does what it does without one.
  #keydown(event: KeyboardEvent): void {
    this.#tabbing = event.key === 'Tab';
    if (event.key !== 'Escape' || !this.shown) return;
    if (this.shown.by === 'keyboard') {
      event.preventDefault();
      event.stopPropagation();
    }
    this.hide();
  }
}
