// The pictures of the joint picker (F-507): each kind drawn as a small
// isometric view of two pieces of a plate, from a few solids. They show how
// a joint goes together, not its real sizes, which only the core knows
// (AD-04).
//
// X runs across the seam, from piece `a` to piece `b`, Y along it and Z up.
// The eye looks along (-1, -1, -1), so it sees the faces that look towards
// +X, +Y and +Z.

import type { JointKind } from '../core/types';

/** What a solid is: one of the two pieces, a detail that stands out, such as a printed key, or a bought part. */
export type Role = 'a' | 'b' | 'key' | 'metal';

/** One polygon or line of a picture, in the order they are painted. */
export interface Shape {
  role: Role;
  /** SVG path data. */
  d: string;
  /** How much light the face gets, from 0 to 1, or `null` for a line. */
  light: number | null;
}

export interface Picture {
  viewBox: string;
  shapes: Shape[];
}

type Point = [number, number];
type Vec3 = [number, number, number];
type Axis = 0 | 1 | 2;

/**
 * An outline moved along an axis: a plate, a pin or a lug. The outline lies
 * on the two other axes, in their order X, Y, Z.
 */
interface Prism {
  role: Role;
  axis: Axis;
  outline: Point[];
  from: number;
  to: number;
}

/** A pocket in the top of what was drawn before it. */
interface Pocket {
  role: Role;
  pocket: Point[];
  top: number;
  floor: number;
}

type Solid = Prism | Pocket;

/** The plate each picture cuts in two: how far a piece reaches, how wide and how thick it is. */
const REACH = 24;
const WIDTH = 40;
const THICK = 9;
/** How far the pieces are drawn apart. */
const APART = 17;
/** How high a piece is lifted that slides in from above. */
const LIFTED = 14;

const rect = (u0: number, v0: number, u1: number, v1: number): Point[] => [
  [u0, v0],
  [u1, v0],
  [u1, v1],
  [u0, v1],
];

const moved = (outline: Point[], du: number, dv = 0): Point[] => outline.map(([u, v]) => [u + du, v + dv]);

/** Points on a circle about `u`, `v`, from one angle to another, in degrees. */
function arc([u, v]: Point, r: number, from: number, to: number, steps = 14): Point[] {
  return Array.from({ length: steps + 1 }, (_, i) => {
    const at = ((from + ((to - from) * i) / steps) * Math.PI) / 180;
    return [u + r * Math.cos(at), v + r * Math.sin(at)];
  });
}

const circle = (centre: Point, r: number): Point[] => arc(centre, r, 0, 345, 23);

const plate = (role: Role, outline: Point[], from = 0, to = THICK): Prism => ({ role, axis: 2, outline, from, to });
/** A solid with the same section all along the seam. */
const along = (role: Role, outline: Point[], from = 0, to = WIDTH): Prism => ({ role, axis: 1, outline, from, to });
/** A round solid across the seam, about `y`, `z`. */
const round = (role: Role, y: number, z: number, r: number, from: number, to: number): Prism => ({
  role,
  axis: 0,
  outline: circle([y, z], r),
  from,
  to,
});

/** Both pieces with one line between them, `seam`, from y = 0 to the plate's width. */
function through(seam: Point[], apart: number): [Point[], Point[]] {
  return [
    [[-REACH, 0], ...seam, [-REACH, WIDTH]],
    moved([[REACH, 0], ...seam, [REACH, WIDTH]], apart),
  ];
}

const FINGERS = 4;
/** A square wave of fingers, `reach` deep. */
function fingers(reach: number): Point[] {
  const wide = WIDTH / (2 * FINGERS);
  return Array.from({ length: 2 * FINGERS }, (_, i): Point[] => {
    const x = i % 2 === 0 ? reach / 2 : -reach / 2;
    return [
      [x, i * wide],
      [x, (i + 1) * wide],
    ];
  }).flat();
}

/** Where two tails or heads sit along the seam. */
const TWO = [WIDTH * 0.26, WIDTH * 0.74];

/** Tails that widen away from piece `a`. */
const TAILS: Point[] = TWO.flatMap((y): Point[] => [
  [0, y - 3.4],
  [8, y - 6],
  [8, y + 6],
  [0, y + 3.4],
]);

const HEADS: Point[] = TWO.flatMap((y) => [[0, y - 2.6] as Point, ...arc([6, y], 4.9, -148, 148, 22), [0, y + 2.6] as Point]);

/** Half of a bow tie in piece `side`: narrow at the seam. */
const halfTie = (side: 1 | -1, y: number): Point[] => [
  [0, y - 3],
  [side * 9, y - 6],
  [side * 9, y + 6],
  [0, y + 3],
];

/** A bow tie across the seam. */
const tie = (y: number): Point[] => [
  [-9, y - 6],
  [0, y - 3],
  [9, y - 6],
  [9, y + 6],
  [0, y + 3],
  [-9, y + 6],
];

/** The solids of each kind, the farthest from the eye first. */
const SOLIDS: Record<JointKind, () => Solid[]> = {
  screw_flange: () => {
    const thin = 3;
    const lug = (role: Role, x: number, y: number): Prism => ({
      role,
      axis: 0,
      outline: rect(y - 7.5, thin, y + 7.5, thin + 10),
      from: x,
      to: x + 4.5,
    });
    const [near, far] = [WIDTH * 0.76, WIDTH * 0.24];
    return [
      plate('a', rect(-REACH, 0, 0, WIDTH), 0, thin),
      ...[far, near].flatMap((y): Solid[] => [
        round('metal', y - 3, thin + 5, 2.6, -16, -13),
        round('metal', y - 3, thin + 5, 1.4, -13, -4.5),
        lug('a', -4.5, y),
        round('metal', y - 3, thin + 5, 1.4, 0, 6),
        round('a', y + 4, thin + 5, 1.5, 0, 4),
      ]),
      plate('b', rect(APART, 0, REACH + APART, WIDTH), 0, thin),
      ...[far, near].map((y) => lug('b', APART, y)),
    ];
  },
  pins: () => [
    plate('a', rect(-REACH, 0, 0, WIDTH)),
    ...[0.2, 0.5, 0.8].map((y) => round('a', WIDTH * y, THICK / 2, 2.2, 0, 8)),
    plate('b', rect(APART, 0, REACH + APART, WIDTH)),
  ],
  glue_tabs: () => {
    const thin = 2.6;
    return [
      plate('a', rect(-REACH, 0, 0, WIDTH), 0, thin),
      plate('b', rect(APART, 0, REACH + APART, WIDTH), 0, thin),
      ...TWO.map((y) => plate('a', rect(-10, y - 7, 11, y + 7), thin, thin + 2.6)),
    ];
  },
  lap: () => {
    const half = THICK / 2;
    return [
      along('a', [[-REACH, 0], [12, 0], [12, half], [0, half], [0, THICK], [-REACH, THICK]]),
      along('b', moved([[12, 0], [REACH, 0], [REACH, THICK], [0, THICK], [0, half], [12, half]], APART)),
    ];
  },
  scarf: () => [
    along('a', [[-REACH, 0], [17, 0], [17, 1.2], [-5, THICK], [-REACH, THICK]]),
    along('b', moved([[17, 0], [REACH, 0], [REACH, THICK], [-5, THICK], [-5, THICK - 1.2]], APART + 3)),
  ],
  finger: () => {
    const [a, b] = through(fingers(11), APART);
    return [plate('a', a), plate('b', b)];
  },
  puzzle: () => {
    const [a, b] = through([[0, 0], ...HEADS, [0, WIDTH]], 0);
    return [plate('b', b), plate('a', a, LIFTED, LIFTED + THICK)];
  },
  bow_tie: () => {
    const floor = THICK - 3.5;
    const apart = 2;
    return [
      plate('a', rect(-REACH, 0, 0, WIDTH)),
      ...TWO.map((y): Solid => ({ role: 'a', pocket: halfTie(-1, y), top: THICK, floor })),
      plate('b', rect(apart, 0, REACH + apart, WIDTH)),
      ...TWO.map((y): Solid => ({ role: 'b', pocket: moved(halfTie(1, y), apart), top: THICK, floor })),
      ...TWO.map((y) => plate('key', moved(tie(y), apart / 2), THICK + 11, THICK + 14.5)),
    ];
  },
  dovetail: () => {
    const [a, b] = through([[0, 0], ...TAILS, [0, WIDTH]], 0);
    return [plate('b', b), plate('a', a, LIFTED, LIFTED + THICK)];
  },
  slide_catch: () => {
    const stop = 2.4;
    const [a, b] = through([[0, 0], ...TAILS, [0, WIDTH]], 0);
    return [
      plate('b', rect(0, 0, REACH, WIDTH), 0, stop),
      plate('b', b, stop),
      plate('a', a, LIFTED + stop, LIFTED + THICK),
      { role: 'key', axis: 1, outline: [[0, LIFTED + 4.4], [1.6, LIFTED + 5.6], [0, LIFTED + 6.8]], from: WIDTH / 2 - 3.2, to: WIDTH / 2 + 3.2 },
    ];
  },
  v_guide: () => {
    const [low, mid, high] = [0.8, THICK / 2, THICK - 0.8];
    return [
      along('a', [[-REACH, 0], [0, 0], [0, low], [4.6, mid], [0, high], [0, THICK], [-REACH, THICK]]),
      along('b', moved([[0, 0], [REACH, 0], [REACH, THICK], [0, THICK], [0, high], [4.6, mid], [0, low]], APART)),
    ];
  },
  tongue_groove: () => {
    const [low, high] = [THICK / 3, (2 * THICK) / 3];
    return [
      along('a', [[-REACH, 0], [0, 0], [0, low], [5, low], [5, high], [0, high], [0, THICK], [-REACH, THICK]]),
      along('b', moved([[0, 0], [REACH, 0], [REACH, THICK], [0, THICK], [0, high], [5, high], [5, low], [0, low]], APART)),
    ];
  },
};

/** A point of an outline at `w` along the axis, in space. */
function placed(axis: Axis, [u, v]: Point, w: number): Vec3 {
  return axis === 0 ? [w, u, v] : axis === 1 ? [u, w, v] : [u, v, w];
}

/** Where a point shows on the page. */
function shown([x, y, z]: Vec3): Point {
  return [(x - y) * Math.cos(Math.PI / 6), (x + y) / 2 - z];
}

/** The light on a face with the normal `n`: most on top, least on what looks across the seam. */
function lightOn([x, y, z]: Vec3): number {
  return 0.7 * x * x + 0.85 * y * y + z * z;
}

/** Edges that turn by less than this are one round face, with no line between them. */
const ROUND_COS = Math.cos((17 * Math.PI) / 180);

/** An outline's edges with their outward normals, whichever way round it was written. */
function edgesOf(outline: Point[]): { from: Point; to: Point; normal: Point }[] {
  const twice = outline.reduce((sum, [u, v], i) => {
    const [p, q] = outline[(i + 1) % outline.length]!;
    return sum + u * q - p * v;
  }, 0);
  const turn = Math.sign(twice);
  return outline.map((from, i) => {
    const to = outline[(i + 1) % outline.length]!;
    const [du, dv] = [to[0] - from[0], to[1] - from[1]];
    const length = Math.hypot(du, dv) || 1;
    return { from, to, normal: [(turn * dv) / length, (-turn * du) / length] };
  });
}

const facesEye = ([u, v]: Point): boolean => u + v > 1e-6;

/** A shape by its points on the page. */
type Drawn = { role: Role; points: Point[]; light: number | null };

function drawPrism({ role, axis, outline, from, to }: Prism): Drawn[] {
  const at = (p: Point, w: number): Point => shown(placed(axis, p, w));
  const line = (...points: Point[]): Drawn => ({ role, points, light: null });
  const edges = edgesOf(outline);
  const sides = edges
    .map(({ from: p, to: q, normal }, i) => {
      const sharp = ({ normal: other }: { normal: Point }) => !facesEye(other) || other[0] * normal[0] + other[1] * normal[1] < ROUND_COS;
      return {
        normal,
        depth: p[0] + p[1] + q[0] + q[1],
        shapes: [
          { role, points: [at(p, from), at(q, from), at(q, to), at(p, to)], light: lightOn(placed(axis, normal, 0)) },
          line(at(p, from), at(q, from)),
          ...(sharp(edges.at(i - 1)!) ? [line(at(p, from), at(p, to))] : []),
          ...(sharp(edges[(i + 1) % edges.length]!) ? [line(at(q, from), at(q, to))] : []),
        ],
      };
    })
    .filter(({ normal }) => facesEye(normal))
    .sort((one, other) => one.depth - other.depth);
  const cap = outline.map((p) => at(p, to));
  return [
    ...sides.flatMap(({ shapes }) => shapes),
    { role, points: cap, light: lightOn(placed(axis, [0, 0], 1)) },
    line(...cap, cap[0]!),
  ];
}

/** What of the outline `of` lies inside `within`, both on the page and with no dents. */
function common(of: Point[], within: Point[]): Point[] {
  return edgesOf(within).reduce((left, { from, normal }) => {
    const out = ([u, v]: Point) => (u - from[0]) * normal[0] + (v - from[1]) * normal[1];
    return left.flatMap((p, i): Point[] => {
      const next = left[(i + 1) % left.length]!;
      const [here, there] = [out(p), out(next)];
      const kept: Point[] = here <= 0 ? [p] : [];
      if (here < 0 !== there < 0 && here !== there) {
        const at = here / (here - there);
        kept.push([p[0] + at * (next[0] - p[0]), p[1] + at * (next[1] - p[1])]);
      }
      return kept;
    });
  }, of);
}

/** A pocket: its walls, and over them what shows of its floor. */
function drawPocket({ role, pocket, top, floor }: Pocket): Drawn[] {
  const rim = pocket.map((p) => shown(placed(2, p, top)));
  const bottom = common(rim.map(([u, v]): Point => [u, v + top - floor]), rim);
  return [
    { role, points: rim, light: 0.55 },
    { role, points: bottom, light: 0.82 },
    { role, points: [...rim, rim[0]!], light: null },
  ];
}

/** The page every picture has, in its own units, so all show at one scale. */
const PAGE: Point = [96, 70];

/** The kinds with a picture. */
export const PICTURED = Object.keys(SOLIDS) as JointKind[];

/** The picture of `kind`. */
export function jointPicture(kind: JointKind): Picture {
  const drawn = SOLIDS[kind]().flatMap((solid) => ('pocket' in solid ? drawPocket(solid) : drawPrism(solid)));
  const points = drawn.flatMap((shape) => shape.points);
  const middle = (axis: 0 | 1) => {
    const values = points.map((p) => p[axis]);
    return (Math.min(...values) + Math.max(...values)) / 2;
  };
  const corner = [middle(0) - PAGE[0] / 2, middle(1) - PAGE[1] / 2];
  const written = (n: number) => String(Math.round(n * 100) / 100);
  return {
    viewBox: `${corner.map(written).join(' ')} ${PAGE.join(' ')}`,
    shapes: drawn.map(({ role, points, light }) => ({
      role,
      light,
      d: `M${points.map((p) => p.map(written).join(' ')).join('L')}${light === null ? '' : 'Z'}`,
    })),
  };
}
