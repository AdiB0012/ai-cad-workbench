// Jumping to the cause of a blocker (F-906): the row a click asked for
// comes into view, takes the focus and flashes for a moment. The flash is
// played once on the element and kept nowhere, so drawing the row again
// never repeats it.

/** Brings `element` into view and focuses it, and flashes it, or `flashed` in its place. */
export function jumpTo(element: HTMLElement, flashed: HTMLElement = element): void {
  element.scrollIntoView({ block: 'nearest' });
  element.focus({ preventScroll: true });
  flashed.animate(
    { backgroundColor: ['var(--accent-soft)', 'transparent'], borderRadius: ['6px', '6px'] },
    { duration: 1600, easing: 'ease-out' },
  );
}
