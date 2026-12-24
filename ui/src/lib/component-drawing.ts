// The drawing of a component (F-402): from above and from the side, to
// scale and with its main sizes, so a slip in one shows. It counts as the
// spec does: from the mounting face, with X along the length and Z away
// from the mount. It is a drawing of the spec, not of the model.
import type { ComponentDraft, ComponentHoles } from './core';

/** What the drawing shows of a component: its body, and each of the other groups that is known. */
export type Drawn = Pick<ComponentDraft, 'envelope'> &
  Partial<Pick<ComponentDraft, 'flange' | 'boss' | 'shaft' | 'bore' | 'mount'>>;

/** What a shape of the drawing stands for; the stylesheet colours it. */
export type Role = 'body' | 'flange' | 'boss' | 'shaft' | 'bore' | 'hole';

export type Outline =
  | { kind: 'rect'; role: Role; x: number; y: number; w: number; h: number }
  | { kind: 'circle'; role: Role; x: number; y: number; r: number };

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
  const spans = shapes.map((s) =>
    s.kind === 'rect' ? [s.x, s.y, s.x + s.w, s.y + s.h] : [s.x - s.r, s.y - s.r, s.x + s.r, s.y + s.r],
  );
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
const bossX = ({ shaft }: Drawn): number => (shaft?.side === 'mount' ? (shaft.offset_mm ?? 0) : 0);

/** The component from above, looking at the mount. */
export function fromAbove(spec: Drawn): Projection {
  const { envelope: body, flange, boss, shaft, bore, mount } = spec;
  const shapes: Outline[] = [];
  if (flange) shapes.push(middle('flange', flange.length_mm, flange.width_mm));
  shapes.push(
    body.shape === 'cylinder'
      ? { kind: 'circle', role: 'body', x: 0, y: 0, r: (body.diameter_mm ?? 0) / 2 }
      : middle('body', body.length_mm, body.width_mm ?? 0),
  );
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
  ];
  return { shapes, box: around(shapes), sizes };
}

/** The component from the side, with the mounting face at y = 0. */
export function fromSide(spec: Drawn): Projection {
  const { envelope: body, flange, boss, shaft } = spec;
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
  const shapes: Outline[] = [column('body', across, low, tall)];
  const sunk = size('left', low, 0);
  const sizes = [...size('right', low, low + tall), ...sunk];
  if (flange) shapes.push(column('flange', flange.length_mm, 0, flange.thickness_mm));
  if (shaft) {
    const y = shaft.side === 'mount' ? -shaft.length_mm : low + tall;
    shapes.push(column('shaft', shaft.diameter_mm, y, shaft.length_mm, shaft.offset_mm ?? 0));
    sizes.push(...size('left', y, y + shaft.length_mm, false, shaft.side === 'mount' ? sunk.length : 0));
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
