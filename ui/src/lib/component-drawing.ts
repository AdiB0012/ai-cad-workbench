// The drawing beside a component's form (F-402): the component from above
// and from the side, to scale, so a slip in a size shows. It counts as the
// spec does: from the mounting face, with X along the length and Z away
// from the mount. It is a drawing of the form, not of the model.
import type { ComponentDraft, ComponentHoles } from './core';

/** What the drawing shows of a component: its body, and each of the other groups that is known. */
export type Drawn = Pick<ComponentDraft, 'envelope'> &
  Partial<Pick<ComponentDraft, 'flange' | 'boss' | 'shaft' | 'bore' | 'mount'>>;

/** What a shape of the drawing stands for; the stylesheet colours it. */
export type Role = 'body' | 'flange' | 'boss' | 'shaft' | 'bore' | 'hole';

export type Outline =
  | { kind: 'rect'; role: Role; x: number; y: number; w: number; h: number }
  | { kind: 'circle'; role: Role; x: number; y: number; r: number };

/** One view: its shapes in millimetres with y running up, and the box around them. */
export interface Projection {
  shapes: Outline[];
  box: { x: number; y: number; w: number; h: number };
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
  return { shapes, box: around(shapes) };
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
  if (flange) shapes.push(column('flange', flange.length_mm, 0, flange.thickness_mm));
  if (shaft) {
    const y = shaft.side === 'mount' ? -shaft.length_mm : low + tall;
    shapes.push(column('shaft', shaft.diameter_mm, y, shaft.length_mm, shaft.offset_mm ?? 0));
  }
  if (boss) shapes.push(column('boss', boss.diameter_mm, -boss.height_mm, boss.height_mm, bossX(spec)));
  return { shapes, box: around(shapes) };
}
