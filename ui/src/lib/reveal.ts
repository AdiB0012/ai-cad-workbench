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

/** Scrolls `list` as far as `row` needs to be seen in it. The panel around the list stays where it is. */
export function keepInSight(list: HTMLElement, row: HTMLElement): void {
  const [shown, wanted] = [list.getBoundingClientRect(), row.getBoundingClientRect()];
  const above = wanted.top - shown.top;
  const below = wanted.bottom - shown.bottom;
  // A row taller than the list shows its start.
  if (above < 0) list.scrollTop += above;
  else if (below > 0) list.scrollTop += Math.min(above, below);
}
