// Which placed parts run into each other or come too near (F-112), and which
// components lack the room they need (F-404, F-407), in the words of the
// Checks tab and as the viewport shows it. The core compares
// the parts and says what is a finding; this file words one and finds the
// bodies it speaks of. Names come from the model and show as text (F-810).
import type { Collision, CollisionSide, CollisionsView, NoRoom, Vec3, ZoneKind } from './core';
import type { CoreState } from './core-state.svelte';
import { locale, t } from './i18n/index.svelte';
import { featureName, isAlone, placeName } from './names.svelte';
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
  no_room: [],
  touching: [],
  not_compared: [],
  pair_count: 0,
  waiting_count: 0,
  waiting_parts: [],
};

/** The least and the most clearance `set_clearance` takes, in mm: above the first, up to the second. */
export const CLEARANCE_MM = [0, 100] as const;

/** Names a finding as long as the same two things meet, however they do. What lies in several zones of a component is several findings. */
export function clashKey(found: Collision): string {
  const things = [found.a, found.b].map(({ place, item, body }) => `${place}/${item ?? ''}/${body ?? ''}`);
  return [...things, ...(found.kind === 'keep_out' ? [`zone ${found.number}`] : [])].join('|');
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
  // A component that stands by itself is named as its part is, also in a plan, which has no part of it yet.
  return item === null || item === part || isAlone(part) ? at : t('clash.item', { item: itemName(part, item), at });
}

/** A length in mm, to 0.01 mm (NF-21). */
export function mm(value: number): string {
  return new Intl.NumberFormat(locale(), { minimumFractionDigits: 2, maximumFractionDigits: 2 }).format(value);
}

/** A volume in mm³, to three digits that say something. */
function mm3(value: number): string {
  return new Intl.NumberFormat(locale(), value < 100 ? { maximumSignificantDigits: 3 } : { maximumFractionDigits: 0 }).format(value);
}

/** What a zone keeps room for, such as "cables". */
const zoneFor = (zone: ZoneKind): string => t(`components.zone.${zone}`);

/** A move along the project's axes, such as "9.00 mm along −X". */
export function moveText(by: Vec3): string {
  const ways = by.flatMap((along, i) => (Math.abs(along) < 0.0005 ? [] : [t('clash.along', { by: mm(Math.abs(along)), axis: `${along < 0 ? '−' : '+'}${'XYZ'[i]!}` })]));
  return ways.join(', ');
}

/** What would make room for the component that is in the way (F-407), or `null` where no one thing would. */
function remedyText(found: Collision): string | null {
  if (found.kind !== 'overlap' || found.remedy === null) return null;
  const what = sideName(found.a.item === null ? found.b : found.a);
  const { remedy } = found;
  return remedy.kind === 'move'
    ? t('clash.moveIt', { what, way: moveText(remedy.by_mm) })
    : t('clash.tooLong', { what, needs: mm(remedy.needs_mm), has: mm(remedy.has_mm), over: mm(remedy.needs_mm - remedy.has_mm) });
}

/** Whether a finding is a failure, or something to look at. */
export const clashStatus = ({ kind }: Collision): 'fail' | 'warn' => (kind === 'overlap' ? 'fail' : 'warn');

/** The finding's short label: how much two things overlap, whose room one lies in, or how near they come. */
export function clashLabel(found: Collision): string {
  if (found.kind === 'keep_out') return t('clash.keepOut', { what: zoneFor(found.zone) });
  return found.kind === 'overlap' ? t('clash.overlap', { volume: mm3(found.volume_mm3) }) : t('clash.close', { gap: mm(found.gap_mm) });
}

/** Both things with their faces, how deep the one is in the other, and what would help. */
export function clashDetail(found: Collision): string {
  const side = (one: CollisionSide) => (one.faces.length === 0 ? sideName(one) : t('clash.side', { name: sideName(one), faces: one.faces.join(', ') }));
  if (found.kind === 'keep_out') return t('clash.keepOutDetail', { a: sideName(found.a), b: side(found.b), deep: mm(found.deep_mm) });
  const both = t('clash.both', { a: side(found.a), b: side(found.b) });
  if (found.kind === 'close') return both;
  const deep = t('clash.deep', { both, deep: mm(found.deep_mm) });
  const help = remedyText(found);
  return help === null ? deep : `${deep}. ${help}`;
}

/** What the card over the view says of the finding it shows. */
export function clashLine(found: Collision): string {
  const names = { a: sideName(found.a), b: sideName(found.b) };
  if (found.kind === 'keep_out') return t('clash.keepOutLine', { ...names, what: zoneFor(found.zone), deep: mm(found.deep_mm) });
  if (found.kind === 'close') return t('clash.closeLine', { ...names, gap: mm(found.gap_mm) });
  const help = remedyText(found);
  return [t('clash.overlapLine', { ...names, volume: mm3(found.volume_mm3), deep: mm(found.deep_mm) }), ...(help === null ? [] : [help])].join(' ');
}

/** How a component does not fit the space it stands on (F-407): the room it keeps free is less than the component itself. */
export const roomStatus = ({ sticks_out }: NoRoom): 'fail' | 'warn' => (sticks_out ? 'fail' : 'warn');

/** The short label of a component without room: how much too long it is, or that it only stands wrong. */
export function roomLabel({ too_long, space }: NoRoom): string {
  const [worst] = too_long;
  return worst ? t('clash.roomLong', { over: mm(worst.needs_mm - worst.has_mm) }) : t('clash.roomOut', { space });
}

/** What does not fit, by how much, and what would help. */
export function roomDetail({ place, part, space, zone, too_long, move_mm, fits_turned }: NoRoom): string {
  const name = placeName(place, part);
  const what = zone === null ? name : t('clash.withZone', { name, what: zoneFor(zone) });
  const long = too_long.map(({ axis, needs_mm, has_mm }) => t('clash.roomNeeds', { what, space, axis: 'XYZ'[axis]!, needs: mm(needs_mm), has: mm(has_mm) }));
  return [...long, ...(fits_turned ? [t('clash.roomTurned')] : []), ...(move_mm ? [t('clash.roomMove', { what, way: moveText(move_mm) })] : [])].join(' ');
}

/** How the assembly as a whole does: the row above its findings. */
export interface ClashSummary {
  status: 'pass' | 'warn' | 'fail' | 'none';
  detail: string;
}

export function clashSummary(view: CollisionsView): ClashSummary {
  const { findings, no_room, clearance_mm, pair_count, waiting_count, waiting_parts, not_compared } = view;
  const many = (kind: Collision['kind']) => findings.filter((found) => found.kind === kind).length;
  const [overlaps, kept, near, roomless] = [many('overlap'), many('keep_out'), many('close'), no_room.length];
  const said = [
    ...(overlaps > 0 ? [t(overlaps === 1 ? 'clash.oneOverlap' : 'clash.overlaps', { count: overlaps })] : []),
    ...(roomless > 0 ? [t(roomless === 1 ? 'clash.oneRoomless' : 'clash.roomless', { count: roomless })] : []),
    ...(kept > 0 ? [t(kept === 1 ? 'clash.oneKeptOut' : 'clash.keptOut', { count: kept })] : []),
    ...(near > 0 && clearance_mm !== null ? [t(near === 1 ? 'clash.oneNear' : 'clash.near', { count: near, clearance: mm(clearance_mm) })] : []),
  ];
  const worst = [...findings.map(clashStatus), ...no_room.map(roomStatus)];
  const status = worst.includes('fail') ? 'fail' : worst.length > 0 ? 'warn' : 'none';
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
  if (found.kind !== 'close') {
    return {
      kind: clashStatus(found) === 'fail' ? 'overlap' : 'close',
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
  view.moved = [];
  view.setHidden(parts, false);
  view.clash = key;
}
