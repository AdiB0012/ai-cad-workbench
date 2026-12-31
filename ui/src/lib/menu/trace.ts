// The two forms that shape a body from blueprints (F-700, F-101;
// docs/architecture.md, "Files brought in"): one traces an edge of the body
// through the points the user clicks on an image, the other lays a body
// along such lines. Each makes one call of the core, `trace_line` or
// `add_traced_body`, which works out every number in mm (AD-04). The window
// only puts the points in order, to show them and to say which is which.
import type { BlueprintView, EditCall, EditResult, FeatureView, InputValue, PartView, Sheet, TraceEdge, TraceView, Vec3 } from '../core/types';
import { quantityValue } from '../edit/fields';
import { locale, t, type MessageKey } from '../i18n/index.svelte';
import { partName } from '../names.svelte';
import { lengthIn, OPENINGS, type Opening } from './body-over';
import { partCalled, partId } from './shapes';

/** A place on an image, in pixels from its left and top edge. */
export type Px = [number, number];

/** What a new line of each edge is called. */
const LINE_IDS: Record<TraceEdge, string> = { top: 'upper_edge', bottom: 'lower_edge', side: 'side_edge', other_side: 'other_side', front: 'front_outline' };

/** The fewest points a line of each edge has: half an outline of two would be flat. */
export const leastPoints = (edge: TraceEdge): number => (edge === 'front' ? 3 : 2);
/** The most points a line takes. */
export const MOST_POINTS = 100;

/** The first of `base`, `base_2` and so on that no feature is called. */
function freeName(base: string, features: readonly Pick<FeatureView, 'id'>[]): string {
  let id = base;
  for (let n = 2; features.some((f) => f.id === id); n += 1) id = `${base}_${n}`;
  return id;
}

const isUpright = ({ edge }: Pick<TraceView, 'edge'>): boolean => edge === 'top' || edge === 'bottom';

/** The way the body runs whose lines are `traces`, as its lines on side views say, or `null` before the first of them. */
function runs(traces: readonly TraceView[]): 'X' | 'Y' | null {
  const side = traces.find((line) => isUpright(line));
  const [first, last] = [side?.curve_mm[0], side?.curve_mm.at(-1)];
  return first && last ? (first[0] === last[0] ? 'Y' : 'X') : null;
}

/**
 * The edges a line on a blueprint in `plane` can trace, for a body that has
 * the lines `traces`: the core takes no other. Seen from above it is a side.
 * An upright image is the side view the body has already or, square to that,
 * its front view.
 */
export function edgesOn(plane: BlueprintView['blueprint']['plane'], traces: readonly TraceView[]): TraceEdge[] {
  if (plane === 'XY') return ['side', 'other_side'];
  const along = runs(traces);
  if (along === null) return ['top', 'bottom', 'front'];
  return (along === 'X') === (plane === 'XZ') ? ['top', 'bottom'] : ['front'];
}

/** The next edge to trace on a blueprint, or `null` when it has all a body needs. The other side is asked for by nobody: it is the mirror image. */
export function nextEdge(edges: readonly TraceEdge[], traces: readonly TraceView[]): TraceEdge | null {
  const open = traces.filter((line) => !line.followed);
  const wanted = edges.filter((edge) => edge !== 'other_side' && (edge !== 'front' || edges.length === 1));
  return wanted.find((edge) => !open.some((line) => line.edge === edge)) ?? null;
}

/** The lines of `part`. */
export const tracesOf = (traces: readonly TraceView[], part: string | null): TraceView[] => traces.filter((line) => line.part === part);

/** The part a new line goes into: the last one with lines that no body follows yet, else the one in view while nothing is in it, else a new one, which is `''`. */
export function partFor(traces: readonly TraceView[], inView: PartView | null): string {
  const started = traces.filter((line) => !line.followed).at(-1)?.part;
  return started ?? (inView && inView.features.length === 0 ? inView.id : '');
}

/** How a sheet goes on along the axis `along` of the project with each pixel to the right and down. */
const goesOn = ({ right, down }: Sheet, along: 0 | 1): Px => [right[along], down[along]];

/** The axis a line of `edge` runs along on `blueprint`, or `null` for half an outline, whose points keep the order they were clicked in. */
function wayOf(edge: TraceEdge, { blueprint, sheet }: BlueprintView, points: readonly Px[], traces: readonly TraceView[]): 0 | 1 | null {
  if (edge === 'front') return null;
  if (blueprint.plane !== 'XY') return blueprint.plane === 'XZ' ? 0 : 1;
  const along = runs(traces);
  if (along !== null) return along === 'X' ? 0 : 1;
  // On a top view alone the longer way is along the body, as in the core.
  const reach = ([0, 1] as const).map((axis) => {
    const at = points.map((px) => far(px, goesOn(sheet, axis)));
    return Math.max(...at) - Math.min(...at);
  });
  return reach[1]! > reach[0]! ? 1 : 0;
}

const far = ([x, y]: Px, [right, down]: Px): number => x * right + y * down;

/** The points in the order the core counts them: along the body, or as they were clicked. */
export function inOrder(points: readonly Px[], edge: TraceEdge, on: BlueprintView, traces: readonly TraceView[]): Px[] {
  const way = wayOf(edge, on, points, traces);
  if (way === null) return [...points];
  const onWay = goesOn(on.sheet, way);
  return [...points].sort((a, b) => far(a, onWay) - far(b, onWay));
}

/** How near to the way between two points of an outline a click is one between them, as a share of that way. */
const BETWEEN = 0.1;

/** The outline with the point `px`: between the two it was clicked beside, else behind the last. */
function intoOutline(points: readonly Px[], px: Px): Px[] {
  const spot = points.slice(1).findIndex((b, i) => {
    const a = points[i]!;
    const [wide, high] = [b[0] - a[0], b[1] - a[1]];
    const length = Math.hypot(wide, high);
    if (length === 0) return false;
    const share = ((px[0] - a[0]) * wide + (px[1] - a[1]) * high) / length ** 2;
    const beside = Math.abs((px[0] - a[0]) * high - (px[1] - a[1]) * wide) / length;
    return share > BETWEEN && share < 1 - BETWEEN && beside < BETWEEN * length;
  });
  return spot < 0 ? [...points, px] : [...points.slice(0, spot + 1), px, ...points.slice(spot + 1)];
}

/** The points after a click at `px`: without the one it is on, within `reach` pixels, or with one more there. */
export function clicked(points: readonly Px[], px: Px, reach: number, edge: TraceEdge): Px[] {
  const away = points.map((point) => Math.hypot(point[0] - px[0], point[1] - px[1]));
  const nearest = away.indexOf(Math.min(...away));
  if (nearest >= 0 && away[nearest]! <= reach) return points.filter((_, i) => i !== nearest);
  if (points.length >= MOST_POINTS) return [...points];
  const at: Px = [round(px[0]), round(px[1])];
  return edge === 'front' ? intoOutline(points, at) : [...points, at];
}

const round = (px: number): number => Math.round(px * 10) / 10;

/** What the form of a line holds. */
export interface LineValues {
  edge: TraceEdge;
  points: Px[];
  id: string;
  intent: string;
}

/** What the form of a line starts with for `edge` in a part that has `features`, traced on the blueprint `on`. */
export function startLine(edge: TraceEdge, features: readonly Pick<FeatureView, 'id'>[], on: string): LineValues {
  return { edge, points: [], id: freeName(LINE_IDS[edge], features), intent: t(`trace.reason.${edge}`, { blueprint: on }) };
}

/** Where a line goes, and what that part is called: a part there is, by its id, or a new one with `''`. */
export function lineTarget(into: string, parts: PartView[]): { called: string; part: string; made: EditCall | null } {
  return into === '' ? partCalled(t('trace.newPartName'), parts) : { called: partName(into), part: into, made: null };
}

/** The calls that trace the line, or `null` while something it needs is missing. */
export function lineCalls(values: LineValues, target: Pick<ReturnType<typeof lineTarget>, 'part' | 'made'>, blueprint: string): EditCall[] | null {
  const [id, intent] = [values.id.trim(), values.intent.trim()];
  if (id === '' || intent === '' || values.points.length < leastPoints(values.edge)) return null;
  const input = { part: target.part, id, intent, blueprint, edge: values.edge, points_px: values.points };
  return [...(target.made ? [target.made] : []), { tool: 'trace_line', input }];
}

/** The two points the core refused the line for, as they stand in `points`: it turns round between them. */
export function turnsAt(result: EditResult | null | undefined, points: readonly Px[], ordered: readonly Px[]): number[] {
  const why = result?.error?.why;
  if (why?.kind !== 'turns_round') return [];
  return [why.first, why.second].map((n) => points.indexOf(ordered[n - 1]!)).filter((i) => i >= 0);
}

/** The shapes of a section, as the tool names them. */
export const SHAPES = ['round', 'soft', 'boxy'] as const;
export type Shape = (typeof SHAPES)[number];

/** A section the user names, as typed. Its shape is `''` for the body's own. */
export interface SectionValues {
  name: string;
  at_mm: string;
  shape: Shape | '';
}

/** What the form of a body along lines holds. */
export interface BodyValues {
  /** The lines it follows. */
  lines: string[];
  shape: Shape | '';
  /** A length or an expression. Empty for a solid body. */
  wall_mm: string;
  flat_at_mm: string;
  /** The openings the user ticked, or `null` for those the form starts with. */
  open: readonly Opening[] | null;
  sections: SectionValues[];
  from_mm: string;
  to_mm: string;
  id: string;
  intent: string;
}

/** The wall the form starts with, in mm: three lines of a 0.4 mm nozzle. */
const WALL = '1.2';

/** The lines of a part that the tool takes by itself: those no body follows, each edge once. */
const byThemselves = (traces: readonly TraceView[]): string[] => traces.filter((line) => !line.followed).map((line) => line.feature);

/** What the form starts with along the lines `traces` of a part, and what a field has that the user has not touched. */
export function startBody(typed: Partial<BodyValues>, traces: readonly TraceView[], features: readonly FeatureView[], intent: string): BodyValues {
  const taken = (id: string) => features.some((f) => f.id === id || f.id.startsWith(`${id}_`));
  let id = 'body';
  for (let n = 2; taken(id); n += 1) id = `body${n}`;
  const unused = byThemselves(traces);
  return {
    // Once every line has its body, the next one may follow the same.
    lines: unused.length > 0 ? unused : traces.map((line) => line.feature),
    shape: '',
    wall_mm: WALL,
    flat_at_mm: '',
    open: null,
    sections: [],
    from_mm: '',
    to_mm: '',
    id,
    intent,
    ...typed,
  };
}

const followed = ({ lines }: BodyValues, traces: readonly TraceView[]): TraceView[] => traces.filter((line) => lines.includes(line.feature));

/** Whether the underside is flat: no line says where it runs. */
export const isFlat = (values: BodyValues, traces: readonly TraceView[]): boolean => !followed(values, traces).some((line) => line.edge === 'bottom');

/** Whether a front view gives the sections their shape. */
export const hasOutline = (values: BodyValues, traces: readonly TraceView[]): boolean => followed(values, traces).some((line) => line.edge === 'front');

export const isHollow = ({ wall_mm }: BodyValues): boolean => wall_mm.trim() !== '';

/** The openings the form offers, and those of them that are ticked. */
export function openingsOf(values: BodyValues, traces: readonly TraceView[]): { opening: Opening; ticked: boolean }[] {
  const flat = isFlat(values, traces);
  const ticked = values.open ?? [flat ? 'under' : 'end'];
  return OPENINGS.filter((opening) => opening !== 'under' || flat).map((opening) => ({ opening, ticked: ticked.includes(opening) }));
}

/** The edges no line of the body traces, though it needs them, for the user to go on with. */
export function missingEdges(values: BodyValues, traces: readonly TraceView[]): TraceEdge[] {
  const edges = followed(values, traces).map((line) => line.edge);
  return [...(edges.includes('top') ? [] : (['top'] as const)), ...(edges.includes('side') || edges.includes('other_side') ? [] : (['side'] as const))];
}

/** Whether the lines of a part are enough for a body: they say how high and how wide it is. */
export const isTraceable = (traces: readonly TraceView[]): boolean => traces.some(({ edge }) => edge === 'top') && traces.some(({ edge }) => edge === 'side' || edge === 'other_side');

/** Whether a section still lacks its name or its place. */
export const isUnfinished = ({ name, at_mm }: SectionValues): boolean => partId(name) === '' || typeof lengthIn(at_mm) !== 'number';

/** The line above a body that `values` describe: which axis it runs along, 0 for X and 1 for Y, and its places in that order. */
function spine(values: BodyValues, traces: readonly TraceView[]): { axis: 0 | 1; places: Vec3[] } | null {
  const places = followed(values, traces).find((line) => line.edge === 'top')?.curve_mm ?? [];
  const [first, last] = [places[0], places.at(-1)];
  if (!first || !last) return null;
  const axis = Math.abs(last[0] - first[0]) >= Math.abs(last[1] - first[1]) ? 0 : 1;
  return { axis, places: [...places].sort((a, b) => a[axis] - b[axis]) };
}

/** Where a section goes that the user places at `at_mm` on a drawing: how far along the body, to a tenth of a millimetre. */
export function placedAt(at_mm: Vec3, values: BodyValues, traces: readonly TraceView[]): string | null {
  const along = spine(values, traces);
  return along && String(round(at_mm[along.axis]));
}

/** The names of the sections that have a place between the ends of the line above the body, each at its place on that line. */
export function sectionMarks(values: BodyValues, traces: readonly TraceView[]): { at_mm: Vec3; text: string }[] {
  const along = spine(values, traces);
  if (!along) return [];
  const { axis, places } = along;
  return values.sections.flatMap(({ name, at_mm }, i) => {
    const at = lengthIn(at_mm);
    if (typeof at !== 'number') return [];
    const next = places.findIndex((place) => place[axis] >= at);
    const [a, b] = [places[next - 1] ?? places[next], places[next]];
    if (!a || !b || at < a[axis]) return [];
    const share = b[axis] === a[axis] ? 0 : (at - a[axis]) / (b[axis] - a[axis]);
    const on = (n: 0 | 1 | 2) => a[n] + share * (b[n] - a[n]);
    return [{ at_mm: [on(0), on(1), on(2)] as Vec3, text: name.trim() || t('trace.section', { n: i + 1 }) }];
  });
}

/** The call for a body in `part`, without its unfinished sections, with `parameters` the names an expression may use, or `null` while something it needs is missing. */
export function bodyCall(values: BodyValues, part: string, traces: readonly TraceView[], parameters: readonly string[]): EditCall | null {
  const [id, intent] = [values.id.trim(), values.intent.trim()];
  const flat = isFlat(values, traces);
  const used = flat ? (['flat_at_mm', 'from_mm', 'to_mm'] as const) : (['from_mm', 'to_mm'] as const);
  const lengths = Object.fromEntries(used.map((field) => [field, lengthIn(values[field])]));
  const sections = values.sections
    .filter((section) => !isUnfinished(section))
    .map(({ name, at_mm, shape }) => ({ id: partId(name), at_mm: lengthIn(at_mm), ...(shape !== '' && { shape }) }));
  if (id === '' || intent === '' || missingEdges(values, traces).length > 0 || Object.values(lengths).includes(undefined) || (flat && lengths.flat_at_mm === null)) return null;
  const open = openingsOf(values, traces).flatMap(({ opening, ticked }) => (ticked ? [opening] : []));
  if (isHollow(values) && open.length === 0) return null;
  const lines = followed(values, traces).map((line) => line.feature);
  const input: Record<string, InputValue> = {
    part,
    id,
    intent,
    // What each leaves out is what the tool takes by itself.
    ...(lines.join() !== byThemselves(traces).join() && { lines }),
    ...(values.shape !== '' && { shape: values.shape }),
    ...(sections.length > 0 && { sections: sections as unknown as InputValue }),
    ...(Object.fromEntries(Object.entries(lengths).filter(([, length]) => length !== null)) as Record<string, number>),
    ...(isHollow(values) && { wall_mm: quantityValue(values.wall_mm, parameters) as InputValue, open }),
  };
  return { tool: 'add_traced_body', input };
}

/** A number of mm as the window writes it. */
function mm(value: number, digits = 1): string {
  return new Intl.NumberFormat(locale(), { maximumFractionDigits: digits, useGrouping: false }).format(value);
}

/** How far a body is from a line: below a hundredth of a millimetre it says so, since nobody can print or measure less. */
export const nearText = (off_mm: number): string => (off_mm < 0.01 ? `< ${mm(0.01, 2)} mm` : `${mm(off_mm, 2)} mm`);
/** The same for the tag in the view, where nothing else says what the length is. */
const offText = (off_mm: number): string => t('trace.off', { off: nearText(off_mm) });

/** What the core measured of the body: how it runs, and what of the lines it leaves out where they are too near to each other. How near it stays to each line, the view and {@link nearTexts} say. */
export function bodyLines({ ok, measure }: EditResult): string[] {
  const m = measure as Partial<Record<'from_mm' | 'to_mm' | 'left_out_mm', number>>;
  if (!ok || typeof m.from_mm !== 'number' || typeof m.to_mm !== 'number') return [];
  return [
    t('trace.runs', { axis: String(measure.along), from: mm(m.from_mm), to: mm(m.to_mm) }),
    ...((m.left_out_mm ?? 0) >= 0.1 ? [t('trace.shorter', { left: mm(m.left_out_mm!) })] : []),
  ];
}

/** How near the body whose loft is `body` stays to each line it follows. */
export function nearTexts(traces: readonly TraceView[], part: string, body: string): { line: TraceView; text: string }[] {
  return tracesOf(traces, part).flatMap((line) => {
    const near = line.bodies.find((one) => one.feature === body);
    return near ? [{ line, text: nearText(near.off_mm) }] : [];
  });
}

/** Where a body is farthest from the lines it follows, for the tag in the view: one for each body of `traces` that `about` asks for. */
export function farthest(traces: readonly TraceView[], about: (line: TraceView, body: string) => boolean): { at_mm: Vec3; text: string }[] {
  const most = new Map<string, { off_mm: number; at_mm: Vec3 }>();
  for (const line of traces) {
    for (const { feature, off_mm, at_mm } of line.bodies) {
      const key = `${line.part}.${feature}`;
      if (about(line, feature) && off_mm >= (most.get(key)?.off_mm ?? 0)) most.set(key, { off_mm, at_mm });
    }
  }
  return [...most.values()].map(({ off_mm, at_mm }) => ({ at_mm, text: offText(off_mm) }));
}

/** The name of an edge, for a list. */
export const edgeName = (edge: TraceEdge): MessageKey => `trace.edge.${edge}`;
