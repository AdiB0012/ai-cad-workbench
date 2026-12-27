// Which placed parts run into each other or come too near (F-112), in the
// words of the Checks tab and as the viewport shows it. The core compares
// the parts and says what is a finding; this file words one and finds the
// bodies it speaks of. Names come from the model and show as text (F-810).
import type { Collision, CollisionSide, CollisionsView, Vec3 } from './core';
import type { CoreState } from './core-state.svelte';
import { locale, t } from './i18n/index.svelte';
import { featureName, placeName } from './names.svelte';
import type { View } from './view.svelte';
import type { ClashDrawing } from './viewport/clash';
import type { FaceAt } from './viewport/scene';
import type { ParsedMesh } from './viewport/mesh';
import type { Stand } from './viewport/stands';

/** Without a project, or a part at a place, nothing is compared. */
export const NO_COLLISIONS: CollisionsView = {
  state: 'nothing',
  clearance_mm: null,
  findings: [],
  touching: [],
  not_compared: [],
  pair_count: 0,
  waiting_count: 0,
  waiting_parts: [],
};

/** The least and the most clearance `set_clearance` takes, in mm: above the first, up to the second. */
export const CLEARANCE_MM = [0, 100] as const;

/** Names a finding as long as the same two things meet, however they do. */
export function clashKey({ a, b }: Pick<Collision, 'a' | 'b'>): string {
  return [a, b].map(({ place, item, body }) => `${place}/${item ?? ''}/${body ?? ''}`).join('|');
}

/** The finding the viewport shows, or `null` when there is none, such as after an edit that ended it. */
export function clashShown(core: CoreState, view: View): Collision | null {
  return view.clash === null ? null : (core.collisions.findings.find((found) => clashKey(found) === view.clash) ?? null);
}

/** A bought part's own name in its part: `screws[a]` is "Screws a". A copy of a pattern keeps its number. */
function itemName(part: string, item: string): string {
  const steps = item.split('/').map((step) => {
    const [, feature = step, key] = /^(\w+)\[(\w+)\]$/.exec(step) ?? [];
    return key === undefined ? featureName(part, feature) : `${featureName(part, feature)} ${key}`;
  });
  return steps.join(' · ');
}

/** What a finding calls one of its two things. */
export function sideName({ place, part, item }: CollisionSide): string {
  const at = placeName(place, part);
  return item === null ? at : t('clash.item', { item: itemName(part, item), at });
}

/** A length in mm, to 0.01 mm (NF-21). */
export function mm(value: number): string {
  return new Intl.NumberFormat(locale(), { minimumFractionDigits: 2, maximumFractionDigits: 2 }).format(value);
}

/** A volume in mm³, to three digits that say something. */
function mm3(value: number): string {
  return new Intl.NumberFormat(locale(), value < 100 ? { maximumSignificantDigits: 3 } : { maximumFractionDigits: 0 }).format(value);
}

/** The finding's short label: how much two things overlap, or how near they come. */
export function clashLabel(found: Collision): string {
  return found.kind === 'overlap' ? t('clash.overlap', { volume: mm3(found.volume_mm3) }) : t('clash.close', { gap: mm(found.gap_mm) });
}

/** Both things with their faces, and how deep the one is in the other. */
export function clashDetail(found: Collision): string {
  const side = (one: CollisionSide) => (one.faces.length === 0 ? sideName(one) : t('clash.side', { name: sideName(one), faces: one.faces.join(', ') }));
  const both = t('clash.both', { a: side(found.a), b: side(found.b) });
  return found.kind === 'overlap' ? t('clash.deep', { both, deep: mm(found.deep_mm) }) : both;
}

/** What the card over the view says of the finding it shows. */
export function clashLine(found: Collision): string {
  const names = { a: sideName(found.a), b: sideName(found.b) };
  return found.kind === 'overlap'
    ? t('clash.overlapLine', { ...names, volume: mm3(found.volume_mm3), deep: mm(found.deep_mm) })
    : t('clash.closeLine', { ...names, gap: mm(found.gap_mm) });
}

/** How the assembly as a whole does: the row above its findings. */
export interface ClashSummary {
  status: 'pass' | 'warn' | 'fail' | 'none';
  detail: string;
}

export function clashSummary(view: CollisionsView): ClashSummary {
  const { findings, clearance_mm, pair_count, waiting_count, waiting_parts, not_compared } = view;
  const overlaps = findings.filter((found) => found.kind === 'overlap').length;
  const near = findings.length - overlaps;
  const said = [
    ...(overlaps > 0 ? [t(overlaps === 1 ? 'clash.oneOverlap' : 'clash.overlaps', { count: overlaps })] : []),
    ...(near > 0 && clearance_mm !== null ? [t(near === 1 ? 'clash.oneNear' : 'clash.near', { count: near, clearance: mm(clearance_mm) })] : []),
  ];
  const status = overlaps > 0 ? 'fail' : near > 0 ? 'warn' : 'none';
  if (view.state === 'checking') {
    const left = waiting_count > 0 ? t('clash.left', { count: waiting_count, all: pair_count }) : t('clash.waits', { count: waiting_parts.length });
    return { status, detail: [...said, left].join(' ') };
  }
  if (said.length > 0) return { status, detail: said.join(' ') };
  // What could not be compared may collide, so nothing says that all is well.
  if (not_compared.length > 0) return { status: 'none', detail: t('clash.someNot') };
  return { status: 'pass', detail: clearance_mm === null ? t('clash.none') : t('clash.noneNear', { clearance: mm(clearance_mm) }) };
}

/** How many names a line lists before it only counts the rest. */
const NAMED = 6;

/** `names` in one line, such as "a, b and 3 more". */
export function listed(names: string[]): string {
  const more = names.length - NAMED;
  return more <= 1 ? names.join(', ') : t('clash.more', { names: names.slice(0, NAMED).join(', '), count: more });
}

/** The pairs of places whose parts touch, each once, however many of their screws do. */
export function touchLine({ touching }: CollisionsView): string | null {
  const pairs = new Set(touching.filter(({ a, b }) => a.place !== b.place).map(({ a, b }) => t('clash.pair', { a: placeName(a.place, a.part), b: placeName(b.place, b.part) })));
  return pairs.size === 0 ? null : listed([...pairs]);
}

/** The bodies `side` speaks of, as the view draws them. The bought parts of one feature are one body there. */
export function bodiesOf(stands: Stand[], { place, item }: CollisionSide): Stand[] {
  const at = stands.filter((s) => s.place === place && s.standard === (item !== null));
  return item === null ? at : at.filter(({ faces }) => faces.some((names) => names.some((name) => name.startsWith(`${item}.`))));
}

/** The faces, by body, that `side` names. */
function facesOf(stands: Stand[], side: CollisionSide): FaceAt[] {
  return bodiesOf(stands, side).flatMap(({ key, faces }) =>
    faces.flatMap((names, face) => (names.some((name) => side.faces.includes(name)) ? [{ body: key, face }] : [])),
  );
}

/**
 * `found` as the scene draws it over the bodies `stands`. `shape` is the
 * mesh of what the two share, once it is loaded.
 */
export function clashDrawing(found: Collision, stands: Stand[], shape: ParsedMesh | null): ClashDrawing {
  const things = [found.a, found.b].map((side) => new Set(bodiesOf(stands, side).map(({ key }) => key))) as unknown as ClashDrawing['things'];
  if (found.kind === 'overlap') {
    return {
      kind: found.kind,
      things,
      shape: shape && found.shape && { mesh: shape, pose: found.shape.pose },
      gap: null,
      faces: [],
      at: found.at_mm,
      reach: Math.hypot(...found.size_mm) / 2,
    };
  }
  const { from_mm: from, to_mm: to } = found;
  return {
    kind: found.kind,
    things,
    shape: null,
    gap: [from, to],
    faces: [found.a, found.b].flatMap((side) => facesOf(stands, side)),
    at: from.map((x, i) => (x + to[i]!) / 2) as Vec3,
    reach: found.gap_mm / 2,
  };
}

/** Shows a collision in the viewport, or ends it when it shows already. */
export function toggleClash(view: View, found: Collision): void {
  toggleFinding(view, clashKey(found), [found.a.part, found.b.part]);
}

/**
 * Shows the finding `key` about `parts` in the viewport, or ends it when it
 * shows already: in Assemble mode, where its parts stand, and with all of
 * them in view.
 */
export function toggleFinding(view: View, key: string, parts: string[]): void {
  if (view.mode === 'assemble' && view.clash === key) {
    view.clash = null;
    return;
  }
  view.mode = 'assemble';
  view.apart = null;
  view.setHidden(parts, false);
  view.clash = key;
}
