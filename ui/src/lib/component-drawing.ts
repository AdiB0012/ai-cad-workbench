// The drawing of a component (F-402): from above and from the side, to
// scale and with its main sizes, so a slip in one shows. It counts as the
// spec does: from the mounting face, with X along the length and Z away
// from the mount. It is a drawing of the spec, not of the model.
import type { ComponentDraft, ComponentHoles } from './core';

/** What the drawing shows of a component: its body, and each of the other groups that is known. */
export type Drawn = Pick<ComponentDraft, 'envelope'> &
  Partial<Pick<ComponentDraft, 'flange' | 'boss' | 'shaft' | 'bore' | 'mount' | 'rim' | 'hex' | 'span' | 'eyes' | 'rod' | 'category' | 'unknown'>>;

/** What a shape of the drawing stands for; the stylesheet colours it. */
export type Role = 'body' | 'flange' | 'boss' | 'shaft' | 'bore' | 'hole' | 'spring';

export type Outline =
  | { kind: 'rect'; role: Role; x: number; y: number; w: number; h: number }
  | { kind: 'circle'; role: Role; x: number; y: number; r: number }
  | { kind: 'polygon'; role: Role; points: readonly (readonly [number, number])[] };

/** A size drawn beside a view: a line along X below or above it, or along Y at its right or left. */
export interface Dimension {
  at: 'below' | 'above' | 'right' | 'left';
  /** How far out it stands: 0 is next to the view. */
  level: number;
  from: number;
  to: number;
  /** What it says, in millimetres. */
  mm: number;
  /** A diameter. */
  round: boolean;
}

/** One view: its shapes in millimetres with y running up, the box around them, and its sizes. */
export interface Projection {
  shapes: Outline[];
  box: { x: number; y: number; w: number; h: number };
  sizes: Dimension[];
}

/** Where a group's holes sit, counter-clockwise, as the rules engine places them. */
export function holePlaces(holes: ComponentHoles): [number, number][] {
  if (holes.pitch_circle_mm !== undefined && holes.count !== undefined) {
    const r = holes.pitch_circle_mm / 2;
    const count = Math.min(Math.max(Math.trunc(holes.count), 0), 24);
    return Array.from({ length: count }, (_, i) => {
      const angle = (((holes.first_deg ?? 0) + (360 / count) * i) * Math.PI) / 180;
      return [r * Math.cos(angle), r * Math.sin(angle)];
    });
  }
  const xs = holes.spacing_x_mm === undefined ? [0] : [-holes.spacing_x_mm / 2, holes.spacing_x_mm / 2];
  const ys = holes.spacing_y_mm === undefined ? [0] : [-holes.spacing_y_mm / 2, holes.spacing_y_mm / 2];
  if (xs.length + ys.length === 2) return [];
  return ys.flatMap((y) => xs.map((x): [number, number] => [x, y]));
}

function around(shapes: Outline[]): Projection['box'] {
  const spans = shapes.map((s) => {
    if (s.kind === 'rect') return [s.x, s.y, s.x + s.w, s.y + s.h];
    if (s.kind === 'circle') return [s.x - s.r, s.y - s.r, s.x + s.r, s.y + s.r];
    const [xs, ys] = [s.points.map(([x]) => x), s.points.map(([, y]) => y)];
    return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
  });
  const at = (i: number, pick: (...n: number[]) => number) => pick(...spans.map((s) => s[i]!));
  const [x, y] = [at(0, Math.min), at(1, Math.min)];
  return { x, y, w: at(2, Math.max) - x, h: at(3, Math.max) - y };
}

/** The size from `from` to `to`, or none where there is nothing to measure. */
const size = (at: Dimension['at'], from: number, to: number, round = false, level = 0): Dimension[] =>
  to - from > 0 ? [{ at, level, from, to, mm: to - from, round }] : [];
/** The size `mm`, half on each side of the middle. */
const centred = (at: Dimension['at'], mm: number | undefined, round = false, level = 0) =>
  size(at, -(mm ?? 0) / 2, (mm ?? 0) / 2, round, level).map((d) => ({ ...d, mm: mm ?? 0 }));

/** The sizes of the mounting holes, above and at the left of the view, each once. */
function holeSizes(holes: readonly ComponentHoles[]): Dimension[] {
  const all = holes.flatMap((h) =>
    h.pitch_circle_mm === undefined
      ? [...centred('above', h.spacing_x_mm), ...centred('left', h.spacing_y_mm)]
      : centred('above', h.pitch_circle_mm, true),
  );
  const once = all.filter((d, i) => all.findIndex((o) => o.at === d.at && o.mm === d.mm && o.round === d.round) === i);
  // The smaller one stands nearer.
  return (['above', 'left'] as const).flatMap((at) =>
    once
      .filter((d) => d.at === at)
      .sort((a, b) => a.mm - b.mm)
      .map((d, level) => ({ ...d, level })),
  );
}

const middle = (role: Role, w: number, h: number): Outline => ({ kind: 'rect', role, x: -w / 2, y: -h / 2, w, h });

/** The boss stands round a shaft that comes out of the same face. */
const bossX = ({ shaft }: Drawn): number => (shaft && shaft.side !== 'away' ? (shaft.offset_mm ?? 0) : 0);

const box = (role: Role, [x0, x1]: readonly [number, number], [y0, y1]: readonly [number, number]): Outline => ({
  kind: 'rect',
  role,
  x: x0,
  y: y0,
  w: x1 - x0,
  h: y1 - y0,
});

/** How far a bar that is wider than its eye stays off the eye's rim, as the rules engine draws it. */
const RIM_GAP = 0.5;

/** Whether it lies on its mounting face, held by its eyes. One whose eyes nobody knows lies there too, without them. */
export const lies = ({ span, eyes, unknown }: Pick<Drawn, 'span' | 'eyes' | 'unknown'>): boolean =>
  span !== undefined && (eyes !== undefined || unknown?.includes('eyes') === true);

/**
 * A component held by its eyes, lying along X from the middle of the first
 * one: from above, or from the side with the flat side of the eyes at y = 0.
 * The housing is as long as it can be and the spring goes from eye to eye,
 * since no maker says where they end (crates/acw-rules/src/component/link.rs).
 */
function lying(spec: Drawn, above: boolean): Projection | null {
  const { envelope: body, span, eyes, rod } = spec;
  if (!span || !lies(spec)) return null;
  const two = spec.category !== 'ball_joint';
  const beyond = Math.max(body.length_mm - span.longest_mm, 0);
  const past = two ? beyond / 2 : beyond;
  const tall = (body.shape === 'cylinder' ? body.diameter_mm : body.height_mm) ?? 0;
  const wide = above && body.shape === 'box' ? (body.width_mm ?? 0) : tall;
  const middle = above ? 0 : (eyes?.width_mm ?? tall) / 2;
  const across = (mm: number) => [middle - mm / 2, middle + mm / 2] as const;
  const clear = past + RIM_GAP;
  const ends = eyes ? ([clear, span.longest_mm - (two ? clear : 0)] as const) : ([-past, span.longest_mm + (two ? past : 0)] as const);
  const shapes: Outline[] = [];
  const rodWide = rod?.diameter_mm ?? wide;
  if (span.shortest_mm === undefined) {
    shapes.push(box('shaft', ends, across(rodWide)));
  } else {
    const housing = rod?.housing_mm ?? wide;
    const end = Math.max(span.shortest_mm - clear - RIM_GAP, clear);
    shapes.push(box('shaft', [end, ends[1]], across(rodWide)), box('body', [ends[0], end], across(housing)));
    if (housing < wide) shapes.push(box('spring', ends, across(wide)));
  }
  for (const x of two ? [0, span.longest_mm] : [0]) {
    if (!eyes) {
      // As wide as the body, so what clears it clears the real one.
      if (past > 0) shapes.push(box('flange', [x - past, x + past], across(wide)));
    } else if (above) shapes.push({ kind: 'circle', role: 'flange', x, y: 0, r: past }, { kind: 'circle', role: 'hole', x, y: 0, r: eyes.hole_mm / 2 });
    else shapes.push(box('flange', [x - past, x + past], [0, eyes.width_mm]));
  }
  const widest = Math.max(rodWide, span.shortest_mm === undefined ? 0 : wide);
  const sizes = above
    ? [
        ...size('below', 0, span.longest_mm),
        ...(span.shortest_mm === undefined ? [] : size('above', 0, span.shortest_mm)),
        ...size('below', -past, span.longest_mm + (two ? past : 0), false, 1),
        ...size('right', ...across(widest), body.shape === 'cylinder' || widest === rodWide),
      ]
    : size('left', 0, eyes?.width_mm ?? tall);
  return { shapes, box: around(shapes), sizes };
}

/** The corners of a wheel's hex, two of them on the X axis. */
function hexagon(across: number): [number, number][] {
  const r = across / Math.sqrt(3);
  return Array.from({ length: 6 }, (_, i) => [r * Math.cos((i * Math.PI) / 3), r * Math.sin((i * Math.PI) / 3)]);
}

/** The component from above, looking at the mount. */
export function fromAbove(spec: Drawn): Projection {
  const { envelope: body, flange, boss, shaft, bore, mount, rim, hex, rod } = spec;
  const flat = lying(spec, true);
  if (flat) return flat;
  const shapes: Outline[] = [];
  if (flange) shapes.push(middle('flange', flange.length_mm, flange.width_mm));
  shapes.push(
    body.shape === 'cylinder'
      ? { kind: 'circle', role: 'body', x: 0, y: 0, r: (body.diameter_mm ?? 0) / 2 }
      : middle('body', body.length_mm, body.width_mm ?? 0),
  );
  if (rim) shapes.push({ kind: 'circle', role: 'bore', x: 0, y: 0, r: rim.diameter_mm / 2 });
  if (hex) shapes.push({ kind: 'polygon', role: 'hole', points: hexagon(hex.across_mm) });
  if (rod) shapes.push({ kind: 'circle', role: 'shaft', x: 0, y: 0, r: rod.diameter_mm / 2 });
  if (boss) shapes.push({ kind: 'circle', role: 'boss', x: bossX(spec), y: 0, r: boss.diameter_mm / 2 });
  if (bore) shapes.push({ kind: 'circle', role: 'bore', x: 0, y: 0, r: bore.diameter_mm / 2 });
  if (shaft) shapes.push({ kind: 'circle', role: 'shaft', x: shaft.offset_mm ?? 0, y: 0, r: shaft.diameter_mm / 2 });
  for (const holes of mount?.holes ?? []) {
    // A threaded hole shows as wide as its screw.
    const r = (holes.diameter_mm ?? Number(holes.thread.slice(1))) / 2;
    for (const [x, y] of holePlaces(holes)) shapes.push({ kind: 'circle', role: 'hole', x, y, r });
  }
  const holes = holeSizes(mount?.holes ?? []);
  const sizes = [
    ...centred('below', body.shape === 'cylinder' ? body.diameter_mm : body.length_mm, body.shape === 'cylinder'),
    ...(body.shape === 'cylinder' ? [] : centred('right', body.width_mm)),
    ...holes,
    ...centred('above', flange?.length_mm, false, holes.filter((d) => d.at === 'above').length),
    ...centred('left', hex?.across_mm),
  ];
  return { shapes, box: around(shapes), sizes };
}

/** The component from the side, with the mounting face at y = 0. */
export function fromSide(spec: Drawn): Projection {
  const { envelope: body, flange, boss, shaft, span, rod } = spec;
  const flat = lying(spec, false);
  if (flat) return flat;
  const across = body.shape === 'cylinder' ? (body.diameter_mm ?? 0) : body.length_mm;
  const tall = body.shape === 'cylinder' ? body.length_mm : (body.height_mm ?? 0);
  const low = 0 - (body.sinks_mm ?? 0);
  const column = (role: Role, w: number, y: number, h: number, x = 0): Outline => ({
    kind: 'rect',
    role,
    x: x - w / 2,
    y,
    w,
    h,
  });
  // A drive shaft is a bar with a thicker end on both sides.
  const end = span && rod ? tall - span.longest_mm : 0;
  const shapes: Outline[] =
    rod && end > 0 && 2 * end < tall
      ? [column('shaft', rod.diameter_mm, 0, tall), column('body', across, 0, end), column('body', across, tall - end, end)]
      : [column('body', across, low, tall)];
  const sunk = size('left', low, 0);
  const sizes = [...size('right', low, low + tall), ...sunk];
  if (flange) shapes.push(column('flange', flange.length_mm, 0, flange.thickness_mm));
  if (shaft) {
    const far = low + tall;
    const at = shaft.side === 'mount' ? [-shaft.length_mm] : shaft.side === 'away' ? [far] : [-shaft.length_mm, far];
    for (const y of at) shapes.push(column('shaft', shaft.diameter_mm, y, shaft.length_mm, shaft.offset_mm ?? 0));
    const y = at[0]!;
    sizes.push(...size('left', y, y + shaft.length_mm, false, shaft.side === 'away' ? 0 : sunk.length));
  }
  if (boss) shapes.push(column('boss', boss.diameter_mm, -boss.height_mm, boss.height_mm, bossX(spec)));
  return { shapes, box: around(shapes), sizes };
}

/** Where a view stands on the sheet, in pixels: its middle, and the corner its name starts from. */
export interface Placed {
  view: Projection;
  x: number;
  y: number;
  label: { x: number; y: number };
}

/** The room one row of sizes takes, and a view's edge without one. */
export const ROW = 22;
const EDGE = 12;
/** The room above a view for its name. */
const NAME = 22;

/** The room the sizes of `view` need on each side, in pixels. */
function margins({ sizes }: Projection): Record<Dimension['at'], number> {
  const room = (at: Dimension['at']) => {
    const rows = sizes.filter((d) => d.at === at).map((d) => d.level + 1);
    return EDGE + (rows.length > 0 ? 8 + ROW * Math.max(...rows) : 0);
  };
  return { above: room('above') + NAME, below: room('below'), left: room('left'), right: room('right') };
}

/**
 * Both views on a sheet of `width` by `height` pixels at one scale, in
 * pixels a millimetre: beside each other or one below the other, whichever
 * draws them larger.
 */
export function sheet(views: readonly [Projection, Projection], width: number, height: number): { scale: number; placed: Placed[] } {
  const m = views.map(margins);
  const wide = m.map((o) => o.left + o.right);
  const high = m.map((o) => o.above + o.below);
  const sum = (n: number[]) => n[0]! + n[1]!;
  const w = views.map((v) => v.box.w);
  const h = views.map((v) => v.box.h);
  /** The least of the scales; a view of no size fits at any, so it has no say. */
  const least = (...n: number[]) => {
    const scales = n.filter((v) => Number.isFinite(v));
    return scales.length > 0 ? Math.max(Math.min(...scales), 0.01) : 1;
  };
  const beside = least((width - sum(wide)) / sum(w), ...views.map((_, i) => (height - high[i]!) / h[i]!));
  const below = least((height - sum(high)) / sum(h), ...views.map((_, i) => (width - wide[i]!) / w[i]!));
  const row = beside >= below;
  const scale = Math.max(beside, below);
  // Each view gets the room it needs; what is left goes to both alike.
  const need = views.map((_, i) => (row ? wide[i]! + w[i]! * scale : high[i]! + h[i]! * scale));
  const spare = ((row ? width : height) - sum(need)) / 2;
  let at = 0;
  const placed = views.map((view, i): Placed => {
    const cell = need[i]! + spare;
    const start = at;
    at += cell;
    const along = (from: number, size: number, before: number, after: number) => from + before + (size - before - after) / 2;
    const { left, right, above, below } = m[i]!;
    return row
      ? { view, x: along(start, cell, left, right), y: along(0, height, above, below), label: { x: start + EDGE, y: EDGE } }
      : { view, x: along(0, width, left, right), y: along(start, cell, above, below), label: { x: EDGE, y: start + EDGE } };
  });
  return { scale, placed };
}
