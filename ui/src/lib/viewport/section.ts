// The section view's slider (F-109): where the cut sits, as a view setting
// of the window, along the model's extent on one axis.

/** A slider step of 1, 2 or 5 times a power of ten, about a 500th of `span`, at least 0.01 mm. */
export function stepFor(span: number): number {
  const rough = Math.max(span / 500, 0.01);
  const power = 10 ** Math.floor(Math.log10(rough));
  const step = [1, 2, 5, 10].map((m) => m * power).find((s) => s >= rough) ?? rough;
  return Number(step.toPrecision(1));
}

/**
 * `at` as the slider can hold it: on a step from `low`, inside `low` to
 * `high`. The browser snaps the slider the same way, so the cut, its label
 * and the slider agree. A `high` that is no whole number of steps from
 * `low` is out of reach; the cut there would hide nothing.
 */
export function snapped(at: number, [low, high]: [number, number]): number {
  const step = stepFor(high - low);
  const steps = Math.floor((high - low) / step + 1e-9);
  const n = Math.min(Math.max(Math.round((at - low) / step), 0), steps);
  return Number((low + n * step).toFixed(6));
}

/** Where along `span` a cut at `at` lies, from 0 to 1. */
export function share(at: number, [low, high]: [number, number]): number {
  return high > low ? Math.min(Math.max((at - low) / (high - low), 0), 1) : 0.5;
}

/** The cut at `share` of `span`, on the slider's steps. */
export function at(part: number, span: [number, number]): number {
  return snapped(span[0] + part * (span[1] - span[0]), span);
}
