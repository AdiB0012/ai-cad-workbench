// Small isometric drawings from a few solids, such as those of the joint
// picker (F-507) and of the fit coupon (F-501). `SolidPicture.svelte` shows
// them in the colours of the window.
//
// The eye looks along (-1, -1, -1), with Z up, so it sees the faces that
// look towards +X, +Y and +Z.

/**
 * What a solid is: one of two pieces, a detail that stands out, such as a
 * printed key, a bought part, the printer's plate (`bed`), or what two parts
 * share where they run into each other (`clash`). `ghost` shows what is
 * behind it, `mild` and `steep` are the overhang map's colours, and `paper`
 * and `ink` draw a sign. What shows through a hole is `open`, `arrow` is a
 * line that says which way a piece goes, `guide` one that is only thought, and
 * `tick` on `done` says that something is finished.
 */
export type Role = 'a' | 'b' | 'key' | 'metal' | 'bed' | 'clash' | 'ghost' | 'mild' | 'steep' | 'paper' | 'ink' | 'open' | 'arrow' | 'guide' | 'tick' | 'done';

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

export type Point = [number, number];
export type Vec3 = [number, number, number];
type Axis = 0 | 1 | 2;

/**
 * An outline moved along an axis: a plate, a pin or a lug. The outline lies
 * on the two other axes, in their order X, Y, Z.
 */
export interface Prism {
  role: Role;
  axis: Axis;
  outline: Point[];
  from: number;
  to: number;
  /** The outline at `to` of a solid that tapers, such as a cone, point for point. */
  tip?: Point[];
}

/**
 * A pocket in the top of what was drawn before it, or a hole through it.
 * With `axis`, it is in the face that looks along that one, and `top` and
 * `floor` are places on it.
 */
export interface Pocket {
  role: Role;
  pocket: Point[];
  axis?: Axis;
  top: number;
  floor: number;
  through?: true;
}

/** An arrow straight up or down, from one height to another. */
export interface Arrow {
  arrow: [number, number];
  from: number;
  to: number;
}

/** A line through points in space, such as an axis or an edge. */
export interface Line {
  role: Role;
  line: Vec3[];
}

/** A flat sign on the page about a point in space, such as a tick: a line, or filled. */
export interface Sign {
  role: Role;
  sign: Point[];
  at: Vec3;
  filled?: true;
}

export type Solid = Prism | Pocket | Arrow | Line | Sign;

export const rect = (u0: number, v0: number, u1: number, v1: number): Point[] => [
  [u0, v0],
  [u1, v0],
  [u1, v1],
  [u0, v1],
];

export const moved = (outline: Point[], du: number, dv = 0): Point[] => outline.map(([u, v]) => [u + du, v + dv]);

/** Points on a circle about `u`, `v`, from one angle to another, in degrees. */
export function arc([u, v]: Point, r: number, from: number, to: number, steps = 14): Point[] {
  return Array.from({ length: steps + 1 }, (_, i) => {
    const at = ((from + ((to - from) * i) / steps) * Math.PI) / 180;
    return [u + r * Math.cos(at), v + r * Math.sin(at)];
  });
}

export const circle = (centre: Point, r: number): Point[] => arc(centre, r, 0, 345, 23);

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

/** A shape by its points on the page. */
type Drawn = { role: Role; points: Point[]; light: number | null };

function drawPrism({ role, axis, outline, from, to, tip = outline }: Prism): Drawn[] {
  const at = (p: Point, w: number): Point => shown(placed(axis, p, w));
  const line = (...points: Point[]): Drawn => ({ role, points, light: null });
  const edges = edgesOf(outline).map((edge, i) => {
    const [p, end] = [edge.from, tip[i]!];
    // How far a side leans towards the end it tapers to.
    const lean = ((p[0] - end[0]) * edge.normal[0] + (p[1] - end[1]) * edge.normal[1]) / (to - from);
    return { ...edge, lean, far: [end, tip[(i + 1) % tip.length]!] as const };
  });
  type Edge = (typeof edges)[number];
  const facesEye = ({ normal: [u, v], lean }: Edge): boolean => u + v + lean > 1e-6;
  const sides = edges
    .filter(facesEye)
    .map((edge) => {
      const { from: p, to: q, normal, lean, far } = edge;
      const i = edges.indexOf(edge);
      const sharp = (other: Edge) => !facesEye(other) || other.normal[0] * normal[0] + other.normal[1] * normal[1] < ROUND_COS;
      const long = Math.hypot(1, lean);
      return {
        depth: p[0] + p[1] + q[0] + q[1],
        shapes: [
          {
            role,
            points: [at(p, from), at(q, from), at(far[1], to), at(far[0], to)],
            light: lightOn(placed(axis, [normal[0] / long, normal[1] / long], lean / long)),
          },
          line(at(p, from), at(q, from)),
          ...(sharp(edges.at(i - 1)!) ? [line(at(p, from), at(far[0], to))] : []),
          ...(sharp(edges[(i + 1) % edges.length]!) ? [line(at(q, from), at(far[1], to))] : []),
        ],
      };
    })
    .sort((one, other) => one.depth - other.depth);
  const cap = tip.map((p) => at(p, to));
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

/** A pocket: its walls, and over them what shows of its floor, or of what lies behind a hole. */
function drawPocket({ role, pocket, axis = 2, top, floor, through }: Pocket): Drawn[] {
  const rim = pocket.map((p) => shown(placed(axis, p, top)));
  const bottom = common(pocket.map((p) => shown(placed(axis, p, floor))), rim);
  return [
    { role, points: rim, light: 0.55 },
    // The floor of a deep one lies behind its rim.
    ...(bottom.length > 0 ? [{ role: through ? ('open' as const) : role, points: bottom, light: 0.82 }] : []),
    { role, points: [...rim, rim[0]!], light: null },
  ];
}

function drawArrow({ arrow: [x, y], from, to }: Arrow): Drawn[] {
  const [u, end] = shown([x, y, to]);
  const start = shown([x, y, from])[1];
  const back = end + 4 * Math.sign(start - end);
  return [
    { role: 'arrow', points: [[u, start], [u, end]], light: null },
    { role: 'arrow', points: [[u - 3, back], [u, end], [u + 3, back]], light: null },
  ];
}

function drawSign({ role, sign, at, filled }: Sign): Drawn[] {
  const points = moved(sign, ...shown(at));
  return [{ role, points, light: filled ? 1 : null }];
}

function drawn(solid: Solid): Drawn[] {
  if ('pocket' in solid) return drawPocket(solid);
  if ('arrow' in solid) return drawArrow(solid);
  if ('line' in solid) return [{ role: solid.role, points: solid.line.map(shown), light: null }];
  if ('sign' in solid) return drawSign(solid);
  return drawPrism(solid);
}

const written = (n: number): string => String(Math.round(n * 100) / 100);

/**
 * The picture of `solids`, the farthest from the eye first, on a page of the
 * given width and height. They stand in its middle, unless `about` names the
 * point of the drawing that does.
 */
export function picture(solids: Solid[], [width, height]: Point, about?: Point): Picture {
  const all = solids.flatMap(drawn);
  const points = all.flatMap((shape) => shape.points);
  const middle = (axis: 0 | 1) => {
    const values = points.map((p) => p[axis]);
    return (Math.min(...values) + Math.max(...values)) / 2;
  };
  const [u, v] = about ?? [middle(0), middle(1)];
  return {
    viewBox: `${written(u - width / 2)} ${written(v - height / 2)} ${width} ${height}`,
    shapes: all.map(({ role, points, light }) => ({
      role,
      light,
      d: `M${points.map((p) => p.map(written).join(' ')).join('L')}${light === null ? '' : 'Z'}`,
    })),
  };
}

/** The SVG transform that lays a text on a level face, about the point `at`, for the eye to read along X. */
export function lying(at: Vec3): string {
  const [u, v] = shown(at);
  const along = Math.cos(Math.PI / 6);
  return `matrix(${[along, 0.5, -along, 0.5, u, v].map(written).join(' ')})`;
}
