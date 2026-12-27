// Where the labels of the view stand on the screen (docs/architecture.md,
// "Labels"), in CSS pixels, so they keep a readable size at any zoom. Each
// one stands a little way off the spot it speaks of, away from the middle of
// the model. It covers no other label, no line to one, no spot of one and no
// panel of the window. The first labels choose first; one that finds no room
// stays away until the user turns, moves or zooms the view.

export type Point = [number, number];

/** A box on the screen. */
export interface Rect {
  left: number;
  top: number;
  width: number;
  height: number;
}

/** What a label speaks of: a picked name, a changed size, a finding, or a size to change. */
export type LabelKind = 'name' | 'size' | 'sign' | 'own';

export interface Wanted {
  kind: LabelKind;
  /** The spot it speaks of, on the canvas. */
  spot: Point;
  /** Its width and height. */
  size: Point;
}

/** Where each kind stands when the spot lies in the middle of the model, as the mockups draw them. */
const TOWARDS: Record<LabelKind, Point> = { name: [-0.81, 0.59], size: [0.79, 0.61], sign: [0.74, -0.67], own: [0.79, 0.61] };

/** How far from its spot a label's edge may stand. */
const DISTANCES = [34, 56, 82, 116];
/** How far it may turn from where it would rather stand, in steps of a sixteenth of a turn. */
const TURNS = [0, 1, -1, 2, -2, 3, -3, 4, -4, 5, -5, 6, -6, 7, -7, 8];
/** What stays free around a label, and between it and the edge of the canvas. */
const AIR = 4;
const EDGE = 6;
/** Inside this distance from the model's middle, a spot has no clear way out. */
const NEAR = 90;

/**
 * Where each of `wanted` stands, or `null` for one without room: in the
 * order of `wanted`, on a canvas of `size` whose panels are `taken`.
 * `middle` is the middle of the model on it, and no label covers a point of
 * `clear`. The same input gives the same places, and a small turn of the view
 * moves them a little.
 */
export function placeLabels(wanted: Wanted[], size: Point, taken: Rect[], middle: Point, clear: Point[] = []): (Rect | null)[] {
  const boxes = taken.map((rect) => wider(rect, AIR));
  const lines: [Point, Point][] = [];
  const spots = wanted.map((w) => w.spot);
  return wanted.map(({ kind, spot, size: [width, height] }) => {
    const rather = directionFor(kind, spot, middle);
    for (const distance of DISTANCES) {
      for (const turn of TURNS) {
        const angle = rather + (turn * Math.PI) / 8;
        const [x, y] = [Math.cos(angle), Math.sin(angle)];
        // From the box's middle to its edge, on the way to the spot.
        const inside = Math.min(width / 2 / Math.abs(x), height / 2 / Math.abs(y));
        const [cx, cy] = [spot[0] + x * (distance + inside), spot[1] + y * (distance + inside)];
        const box: Rect = { left: cx - width / 2, top: cy - height / 2, width, height };
        const own: [Point, Point] = [spot, [spot[0] + x * distance, spot[1] + y * distance]];
        const room = wider(box, AIR);
        // In a crowd a frame tries thousands of places, so what costs least comes first.
        const free =
          box.left >= EDGE &&
          box.top >= EDGE &&
          box.left + width <= size[0] - EDGE &&
          box.top + height <= size[1] - EDGE &&
          !boxes.some((other) => overlap(box, other)) &&
          !spots.some((other) => other !== spot && within(other, room)) &&
          !clear.some((point) => within(point, room)) &&
          !boxes.some((other) => meets(own, other)) &&
          !lines.some((line) => meets(line, box));
        if (!free) continue;
        boxes.push(room);
        lines.push(own);
        return box;
      }
    }
    return null;
  });
}

/** How far beside the model a field stands, in pixels. */
const BESIDE = 24;

/**
 * Where the field of a size of `size` pixels opens: beside `model`, which it
 * would else cover while the user looks at what changes there, on the side
 * nearest to `spot`. `null` when no side has the room, on a canvas of `room`
 * whose panels are `taken`.
 */
export function placeBeside(spot: Point, size: Point, room: Point, taken: Rect[], model: Rect): Rect | null {
  const [width, height] = size;
  const [right, bottom] = [model.left + model.width, model.top + model.height];
  const [across, down] = [spot[0] - width / 2, spot[1] - height / 2];
  const sides: Point[] = [
    [right + BESIDE, down],
    [model.left - BESIDE - width, down],
    [across, bottom + BESIDE],
    [across, model.top - BESIDE - height],
  ];
  const boxes = sides
    .map(([left, top]) => heldIn({ left, top, width, height }, room))
    .filter((box) => !overlap(box, model) && !taken.some((other) => overlap(wider(box, AIR), other)));
  const away = (box: Rect) => {
    const [x, y] = lineEnd(spot, box);
    return Math.hypot(x - spot[0], y - spot[1]);
  };
  return boxes.sort((a, b) => away(a) - away(b))[0] ?? null;
}

/** `box` moved so far that it stands on a canvas of `size`; one that is larger begins at its top left. */
export function heldIn(box: Rect, size: Point): Rect {
  const held = (at: number, length: number, room: number) => Math.max(EDGE, Math.min(at, room - EDGE - length));
  return { ...box, left: held(box.left, box.width, size[0]), top: held(box.top, box.height, size[1]) };
}

/** The end of the line from `spot` at the label in `box`: where it meets the box's edge. */
export function lineEnd(spot: Point, box: Rect): Point {
  const [cx, cy] = [box.left + box.width / 2, box.top + box.height / 2];
  const [x, y] = [spot[0] - cx, spot[1] - cy];
  const share = Math.min(1, box.width / 2 / Math.abs(x), box.height / 2 / Math.abs(y));
  return [cx + x * share, cy + y * share];
}

/** The angle a label would rather stand at: its kind's, turned outward the farther its spot lies from the middle. */
function directionFor(kind: LabelKind, spot: Point, middle: Point): number {
  const [x, y] = [spot[0] - middle[0], spot[1] - middle[1]];
  const [kx, ky] = TOWARDS[kind];
  return Math.atan2(ky + (1.5 * y) / NEAR, kx + (1.5 * x) / NEAR);
}

function wider({ left, top, width, height }: Rect, by: number): Rect {
  return { left: left - by, top: top - by, width: width + 2 * by, height: height + 2 * by };
}

function overlap(a: Rect, b: Rect): boolean {
  return a.left < b.left + b.width && b.left < a.left + a.width && a.top < b.top + b.height && b.top < a.top + a.height;
}

/** Whether a point lies in a box. */
export function within([x, y]: Point, { left, top, width, height }: Rect): boolean {
  return x > left && x < left + width && y > top && y < top + height;
}

/** Whether the line from `a` to `b` runs through `box`. */
function meets([a, b]: [Point, Point], box: Rect): boolean {
  // Most lines are nowhere near.
  if (Math.max(a[0], b[0]) <= box.left || Math.min(a[0], b[0]) >= box.left + box.width) return false;
  if (Math.max(a[1], b[1]) <= box.top || Math.min(a[1], b[1]) >= box.top + box.height) return false;
  let [near, far] = [0, 1];
  for (const [start, along, low, high] of [
    [a[0], b[0] - a[0], box.left, box.left + box.width],
    [a[1], b[1] - a[1], box.top, box.top + box.height],
  ] as const) {
    if (along === 0) {
      if (start <= low || start >= high) return false;
      continue;
    }
    const [one, other] = [(low - start) / along, (high - start) / along];
    near = Math.max(near, Math.min(one, other));
    far = Math.min(far, Math.max(one, other));
    if (near >= far) return false;
  }
  return true;
}
