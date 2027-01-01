// How a part lies on the plate, as the issues panel words it (F-506). The
// core measures and scores the ways; this file only words them. Face names
// come from the model and show as text (F-810).
import type { Axis, InputValue, OrientationView, OrientationWay, PartChecks } from './core';
import { locale, t, type MessageKey } from './i18n/index.svelte';
import { isCutFace } from './names.svelte';

/** The direction that points up in a part that lies as modeled. */
export const AS_MODELED = '+Z';

export const AXES: readonly Axis[] = ['X', 'Y', 'Z'];

/** A way to lie on the plate inside a sentence, such as "on wing.end": on a face, or with a direction of the model up. */
export function wayText(way: { face?: string | null; up?: string | null }): string {
  if (way.up === AS_MODELED) return t('orientation.way.asModeled');
  if (way.face) return isCutFace(way.face) ? t('orientation.way.onCut') : t('orientation.way.on', { face: way.face });
  return way.up ? t('orientation.way.up', { axis: way.up }) : t('orientation.way.asModeled');
}

/** A value of the preview's `orientation.lies`: a face, or a direction such as `+X`. */
export function liesText(lies: string): string {
  return wayText(/^[+-][XYZ]$/.test(lies) ? { up: lies } : { face: lies });
}

/** The main load as the list words it: along an axis, or as the part's shape says it. */
export function loadText(load: string | null): string {
  return load === null || load === 'auto' ? t('orientation.load.auto') : t('orientation.load.axis', { axis: load });
}

/** What names a way among those of its part. */
export function wayKey(way: OrientationWay): string {
  return way.face ?? way.up ?? '';
}

/** What `set_orientation` takes to lay `part` down this way. */
export function wayInput(part: string, way: OrientationWay): Record<string, InputValue> {
  return way.face && way.up !== AS_MODELED ? { part, face: way.face } : { part, up: way.up ?? AS_MODELED };
}

/** The way the part lies now, when it was measured. */
function wayNow({ ways }: OrientationView): OrientationWay | undefined {
  return ways.find((way) => way.chosen);
}

/** The way one click lays the part down, when it prints better than now. */
export function betterWay({ better, ways }: OrientationView): OrientationWay | null {
  return (better && ways[0]) || null;
}

/** Whether the panel has something to say on how the part lies. */
export function showsOrientation({ state, error, orientation }: PartChecks): boolean {
  const { scoring, lost, ways } = orientation;
  return scoring || lost !== null || ways.length > 0 || (state === 'checked' && error === null);
}

/** Points out of 100, whole. */
export function points(score: number): string {
  return new Intl.NumberFormat(locale(), { maximumFractionDigits: 0 }).format(score);
}

/** How the part lies, how that scores, and what would print better. */
export function orientationDetail(view: OrientationView): string {
  if (view.lost !== null) return t('orientation.detail.lost', { face: view.face ?? '', why: view.lost });
  const way = wayText(view);
  if (view.scoring) return t('orientation.detail.scoring', { way });
  const now = wayNow(view);
  if (!now) return t('orientation.detail.none', { way });
  const best = betterWay(view);
  if (!best) return t('orientation.detail.best', { way, now: points(now.score) });
  const words = { way, now: points(now.score), best: wayText(best), score: points(best.score) };
  // A way that does not print at all may still have points, so those say nothing then.
  if (!now.fits) return t(best.fits ? 'orientation.detail.tooBig' : 'orientation.detail.better', words);
  if (now.holds) return t('orientation.detail.better', words);
  return t(now.contact_mm2 > 0 ? 'orientation.detail.topples' : 'orientation.detail.noFoot', words);
}

/** What stands in a way's way, or how much support it needs. */
export function wayNote(way: OrientationWay): string {
  if (!way.fits) return t('orientation.note.tooBig');
  if (!way.holds) return t(way.contact_mm2 > 0 ? 'orientation.note.topples' : 'orientation.note.noFoot');
  if (way.support_mm3 <= 0) return t('orientation.note.noSupport');
  const volume = way.support_mm3 / 1000;
  if (volume < 0.05) return t('orientation.note.supportTiny');
  return t('orientation.note.support', { volume: new Intl.NumberFormat(locale(), { maximumFractionDigits: 1 }).format(volume) });
}

/** The four points of a way and their sum, in the order of the table's columns. */
export const COLUMNS: { score: (way: OrientationWay) => number; label: MessageKey; title: MessageKey }[] = [
  { score: (way) => way.score, label: 'orientation.column.score', title: 'orientation.title.score' },
  { score: (way) => way.support_score, label: 'orientation.column.support', title: 'orientation.title.support' },
  { score: (way) => way.strength_score, label: 'orientation.column.strength', title: 'orientation.title.strength' },
  { score: (way) => way.surface_score, label: 'orientation.column.surface', title: 'orientation.title.surface' },
  { score: (way) => way.bed_score, label: 'orientation.column.bed', title: 'orientation.title.bed' },
];
