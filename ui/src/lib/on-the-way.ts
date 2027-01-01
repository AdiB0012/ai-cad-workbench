// What the placed parts meet while the joints move (F-113), in the words of
// the Checks tab and as the viewport shows it. The core moves the joints and
// says where parts run into each other and how near they come; this file words
// one finding and moves the view there. Names come from the model and show as
// text (F-810).
import { bodiesOf, clashDrawing, mm, sideName, toggleFinding } from './collisions';
import type { Asked, OnTheWay, OnTheWayView } from './core';
import type { CoreState } from './core-state.svelte';
import { t } from './i18n/index.svelte';
import { calledAt, jointName, positionText } from './moving';
import type { View } from './view.svelte';
import type { ClashDrawing } from './viewport/clash';
import type { Stand } from './viewport/stands';

/** Without a project, or a joint that moves, nothing is looked at. */
export const NO_WAYS: OnTheWayView = {
  state: 'nothing',
  clearance_mm: null,
  findings: [],
  nearest: null,
  not_compared: [],
  moving_count: 0,
  pair_count: 0,
  waiting_count: 0,
  waiting_parts: [],
};

/** What the words about a position speak of. */
type Joined = Pick<CoreState, 'joints' | 'places'>;

/** Which way `asked` goes from where the parts stand: below 0 or above. */
const down = (asked: Asked): boolean => ('place' in asked ? asked.up_mm : (asked.position[0] ?? 0)) < 0;

/** Names a finding as long as the same two things meet by the same joints to the same side. No collision where the parts stand has such a name. */
export function wayKey({ a, b, asked }: OnTheWay): string {
  const things = [a, b].map(({ place, item, body }) => `${place}/${item ?? ''}/${body ?? ''}`);
  const moved = asked.map((one) => `${'place' in one ? `lift ${one.place}` : one.joint}${down(one) ? '-' : '+'}`);
  return `way ${[...things, ...moved].join('|')}`;
}

/** The finding the viewport shows, or `null` when there is none, such as after an edit that ended it. */
export function wayShown({ onTheWay: { findings, nearest } }: Pick<CoreState, 'onTheWay'>, { clash }: Pick<View, 'clash'>): OnTheWay | null {
  if (clash === null) return null;
  return [...findings, ...(nearest ? [nearest] : [])].find((found) => wayKey(found) === clash) ?? null;
}

/** One joint in a position, such as "steer at 8.53 mm". */
function movedOne(one: Asked, { joints, places }: Joined): string {
  if ('place' in one) {
    const at = positionText(Math.abs(one.up_mm), 'mm');
    return t(down(one) ? 'way.lowered' : 'way.lifted', { place: calledAt(one.place, places), at });
  }
  const kind = joints.find(({ joint }) => joint === one.joint)?.kind;
  // The rod of a shock is no joint of the project's, and slides.
  const at = positionText(one.position[0] ?? 0, kind === undefined || kind === 'slider' ? 'mm' : '°');
  return t(kind === 'ball' ? 'way.tilted' : 'way.at', { joint: jointName(one.joint, places), at });
}

/** Where the joints are, such as "wheel lifted by 6 mm and steer at 8.53 mm". */
export function movedWords(asked: Asked[], joined: Joined): string {
  const [first = '', ...rest] = asked.map((one) => movedOne(one, joined));
  return rest.reduce((one, other) => t('way.two', { one, other }), first);
}

export const wayStatus = ({ kind }: OnTheWay): 'fail' | 'warn' => (kind === 'hit' ? 'fail' : 'warn');

/** The finding's short label. */
export function wayLabel(found: OnTheWay): string {
  return found.kind === 'hit' ? t('way.hit') : t('way.close', { gap: mm(found.gap_mm) });
}

/** Both things with their faces, and where the joints are then. */
export function wayDetail({ a, b, asked }: OnTheWay, joined: Joined): string {
  const [one, other] = [a, b].map((side) => (side.faces.length === 0 ? sideName(side) : t('clash.side', { name: sideName(side), faces: side.faces.join(', ') })));
  return t('way.with', { both: t('clash.both', { a: one!, b: other! }), moved: movedWords(asked, joined) });
}

/** What the card over the view says of the finding it shows. */
export function wayLine(found: OnTheWay, joined: Joined): string {
  const names = { a: sideName(found.a), b: sideName(found.b), moved: movedWords(found.asked, joined) };
  return found.kind === 'hit' ? t('way.hitLine', names) : t('way.closeLine', { ...names, gap: mm(found.gap_mm) });
}

/** How the joints as a whole do: the row above their findings. */
export interface WaySummary {
  status: 'pass' | 'warn' | 'fail' | 'none';
  detail: string;
}

export function waySummary({ state, findings, clearance_mm, not_compared }: OnTheWayView): WaySummary {
  // No finding then says nothing of parts that are to move.
  if (state === 'nothing') return { status: 'none', detail: t('way.nothingMoves') };
  const hits = findings.filter(({ kind }) => kind === 'hit').length;
  const near = findings.length - hits;
  const said = [
    ...(hits > 0 ? [t(hits === 1 ? 'way.oneHit' : 'way.hits', { count: hits })] : []),
    ...(near > 0 && clearance_mm !== null ? [t(near === 1 ? 'way.oneNear' : 'way.near', { count: near, clearance: mm(clearance_mm) })] : []),
  ];
  const status = hits > 0 ? 'fail' : near > 0 ? 'warn' : 'none';
  if (state === 'checking') return { status, detail: [...said, t('way.checking')].join(' ') };
  if (said.length > 0) return { status, detail: said.join(' ') };
  // What could not be moved may collide, so nothing says that all is well.
  if (not_compared.length > 0) return { status: 'none', detail: t('way.someNot') };
  return { status: 'pass', detail: clearance_mm === null ? t('way.none') : t('way.noneNear', { clearance: mm(clearance_mm) }) };
}

/** `found` as the scene draws it over the bodies `stands`, with the parts where the joints have them then. */
export function wayDrawing(found: OnTheWay, stands: Stand[]): ClashDrawing {
  const { a, b } = found;
  if (found.kind === 'close') return clashDrawing(found, stands, null);
  const things = [a, b].map((side) => new Set(bodiesOf(stands, side).map(({ key }) => key))) as unknown as ClashDrawing['things'];
  return { kind: 'overlap', things, shape: null, gap: null, faces: [], at: found.at_mm, reach: 0 };
}

/** Moves the parts to where a finding is and shows it, or puts them back when it shows already. */
export function toggleWay(view: View, found: OnTheWay): void {
  const key = wayKey(found);
  const shown = view.mode === 'assemble' && view.clash === key;
  toggleFinding(view, key, [found.a.part, found.b.part]);
  // In the mode the finding ends in too, the parts stand in their places again.
  view.moved = shown ? [] : found.asked;
}
