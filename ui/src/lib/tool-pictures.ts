// The pictures on the card of each tool of the bars: a small part before the
// tool is used and after it (docs/architecture.md, "Tool bars"). They show
// what a tool does, not what it would do to the user's model. What the tool
// makes, moves or finds is in the accent colour, and the rest in the model's.
//
// X runs to the right and down on the page, Y to the left and down, Z up.

import type { BarTool } from './bar-tools';
import { arc, circle, moved, picture, rect, type Picture, type Point, type Prism, type Role, type Sign, type Solid, type Vec3 } from './isometric';

const upright = (role: Role, outline: Point[], from: number, to: number, tip?: Point[]): Prism => ({ role, axis: 2, outline, from, to, ...(tip ? { tip } : {}) });
/** A solid with the same outline, over X and Z, all along Y. */
const along = (role: Role, outline: Point[], from: number, to: number): Prism => ({ role, axis: 1, outline, from, to });
/** A round solid across X, about `y`, `z`. */
const across = (role: Role, y: number, z: number, r: number, from: number, to: number): Prism => ({ role, axis: 0, outline: circle([y, z], r), from, to });
/** A flat outline that lies at the height `z`. */
const flat = (outline: Point[], z = 0): Prism => upright('a', outline, z, z + 0.4);
const line = (role: Role, ...points: Vec3[]): Solid => ({ role, line: points });

/** What a finished step shows beside it, about a point in space. */
const tick = (at: Vec3): Sign[] => [
  { role: 'done', sign: circle([0, 0], 7), at, filled: true },
  { role: 'tick', sign: [[-3.4, 0.2], [-0.9, 2.8], [3.6, -2.6]], at },
];

/** A file with what it holds written on it. */
const FILE: Point[] = [[-15, -20], [6, -20], [15, -11], [15, 20], [-15, 20]];
const file = (at: Vec3 = [0, 0, 0]): Sign[] => [
  { role: 'paper', sign: FILE, at, filled: true },
  { role: 'ink', sign: [...FILE, FILE[0]!], at },
  { role: 'ink', sign: [[6, -20], [6, -11], [15, -11]], at },
];

/** A square base for what stands on it. */
const base = (height: number, half = 19): Prism => upright('b', rect(-half, -half, half, half), 0, height);
/** The printer's plate. */
const bed = (half = 21): Prism => upright('bed', rect(-half, -half, half, half), 0, 1.5);

/** A small bracket: a foot with a wall. */
const bracket = (role: Role, [x, y]: Point = [0, 0], z = 0, wall = 18): Solid[] => [
  along(role, moved([[-13, 0], [13, 0], [13, 6], [-6, 6], [-6, wall], [-13, wall]], x, z), y - 9, y + 9),
];

/** The outline of a spur gear. */
function gear(teeth: number, tip: number, root: number): Point[] {
  return Array.from({ length: teeth }, (_, i): Point[] =>
    ([[root, -0.6], [tip, -0.32], [tip, 0.32], [root, 0.6]] as const).map(([r, turn]) => {
      const at = (2 * Math.PI * (i + turn / 2)) / teeth;
      return [r * Math.cos(at), r * Math.sin(at)];
    }),
  ).flat();
}

/** A link of a joint: a bar with round ends from the pivot, `turned` by degrees. */
function link(role: Role, turned: number, from: number, to: number): Prism {
  const end = arc([26, 0], 5, -90, 90, 10);
  const pivot = arc([0, 0], 5, 90, 270, 10);
  const [cos, sin] = [Math.cos((turned * Math.PI) / 180), Math.sin((turned * Math.PI) / 180)];
  return upright(role, moved([...end, ...pivot].map(([u, v]): Point => [u * cos - v * sin, u * sin + v * cos]), -13, 0), from, to);
}

/** A beam out of a wall, whose free end hangs down by `sag`. */
function beam(role: Role, sag: number): Solid[] {
  const steps = Array.from({ length: 13 }, (_, i): Point => [-12 + (i / 12) * 34, 13 - sag * (i / 12) ** 2]);
  return [
    along('b', rect(-19, -3, -12, 25), -10, 10),
    along(role, [...steps, ...steps.map(([x, z]): Point => [x, z + 6]).reverse()], -6, 6),
  ];
}

/** A cup whose sides lean out more and more. */
const cup = (side: Role, rim: Role): Solid[] => [
  upright('b', circle([0, 0], 7), 0, 6),
  upright(side, circle([0, 0], 7), 6, 15, circle([0, 0], 10)),
  upright(rim, circle([0, 0], 10), 15, 27, circle([0, 0], 20)),
  upright('b', circle([0, 0], 20), 27, 30),
];

const L_SHAPE: Point[] = [[-15, -15], [15, -15], [15, -3], [-3, -3], [-3, 15], [-15, 15]];
/** Half of a knob, over X and Z. */
const KNOB: Point[] = [[0, 0], [14, 0], [14, 5], [6, 10], [6, 16], [10, 21], [0, 21]];
/** A square with as many points as a circle, so that one runs into the other. */
const SQUARE: Point[] = circle([0, 0], 1).map(([u, v]): Point => {
  const out = 15 / Math.max(Math.abs(u), Math.abs(v));
  return [u * out, v * out];
});
const CORNERS: Point[] = [[-10, -10], [10, -10], [-10, 10], [10, 10]];
/** The four holes two parts share, over Y and Z. */
const SHARED: Point[] = [[-7, 6], [7, 6], [-7, 18], [7, 18]];
const WHEELS = [-15, 15] as const;
const wheel = (x: number, y: number, z: number): Prism => along('b', circle([x, z], 8), y - 4, y + 4);
const HANGER: Point[] = [[-13, 0], [-5, 0], [-5, 14], [13, 14], [13, 21], [-13, 21]];
const LAID: Point[] = moved(HANGER, 0, -10.5);

/** The centre of mass as the view marks it. */
const centre = (at: Vec3): Sign[] => [
  { role: 'paper', sign: circle([0, 0], 6.5), at, filled: true },
  { role: 'ink', sign: [[0, 0], ...arc([0, 0], 6.5, -90, 0, 8)], at, filled: true },
  { role: 'ink', sign: [[0, 0], ...arc([0, 0], 6.5, 90, 180, 8)], at, filled: true },
  { role: 'ink', sign: arc([0, 0], 6.5, 0, 360, 24), at },
];

/** Where the scale shows what lies on it weighs. */
const LABEL: Point[] = rect(12, -30, 34, -18);

interface Scene {
  before: Solid[];
  after: Solid[];
  /** The point of both drawings that stands in the middle of the page. */
  about: Point;
  /** What stands on the drawing, such as a file's kind, about a point of it. */
  text?: { on: 'before' | 'after'; text: string; at: Point };
}

const SCENES: Record<BarTool, () => Scene> = {
  sketch: () => ({
    before: [base(8)],
    after: [base(8), flat(rect(-13, -12, 4, 12), 8), flat(circle([11, 0], 4.5), 8)],
    about: [0, -4],
  }),
  extrude: () => ({
    before: [flat(L_SHAPE)],
    after: [upright('a', L_SHAPE, 0, 16), { arrow: [-9, -9], from: 17, to: 30 }],
    about: [0, -10],
  }),
  revolve: () => ({
    before: [line('guide', [0, 0, -9], [0, 0, 30]), along('a', KNOB, 0, 0.4)],
    after: [
      line('guide', [0, 0, -9], [0, 0, 0]),
      upright('a', circle([0, 0], 14), 0, 5),
      upright('a', circle([0, 0], 14), 5, 10, circle([0, 0], 6)),
      upright('a', circle([0, 0], 6), 10, 16),
      upright('a', circle([0, 0], 6), 16, 21, circle([0, 0], 10)),
      line('guide', [0, 0, 21], [0, 0, 30]),
    ],
    about: [0, -9],
  }),
  loft: () => ({
    before: [flat(SQUARE), flat(circle([0, 0], 7), 24)],
    after: [upright('a', SQUARE, 0, 24, circle([0, 0], 7))],
    about: [0, -8],
  }),
  fillet: () => ({
    before: [along('b', rect(-17, 0, 17, 18), -17, 17), line('arrow', [17, -17, 18], [17, 17, 18])],
    after: [
      along('b', [[-17, 0], [17, 0], [17, 6], [5, 18], [-17, 18]], -17, 17),
      along('a', arc([5, 6], 12, 0, 90, 10), -17, 17),
    ],
    about: [0, -9],
  }),
  hole: () => {
    const block = base(10, 17);
    return {
      before: [block],
      after: [
        block,
        { role: 'a', pocket: circle([0, 0], 6), top: 10, floor: 0, through: true },
        { arrow: [0, 0], from: 21, to: 11 },
        upright('metal', circle([0, 0], 3.4), 21, 31),
        upright('metal', circle([0, 0], 6.5), 31, 35),
      ],
      about: [0, -10],
    };
  },
  pattern: () => {
    const [first, ...copies] = CORNERS.map((at) => (role: Role) => upright(role, circle(at, 5), 5, 13));
    return { before: [base(5), first!('b')], after: [base(5), first!('b'), ...copies.map((copy) => copy('a'))], about: [0, -4] };
  },
  mirror: () => {
    const plate = upright('b', rect(-23, -9, 23, 9), 0, 4);
    const fin = (role: Role, side: 1 | -1): Prism => along(role, [[side * 21, 4], [side * 5, 4], [side * 21, 20]], -5, 5);
    const plane = line('guide', [0, -13, -3], [0, 13, -3], [0, 13, 24], [0, -13, 24], [0, -13, -3]);
    return { before: [plate, fin('b', -1)], after: [plate, fin('b', -1), plane, fin('a', 1)], about: [0, -6] };
  },
  gear: () => {
    const shaft = (from: number, to: number) => upright('metal', circle([0, 0], 3.5), from, to);
    return { before: [shaft(0, 28)], after: [shaft(0, 8), upright('a', gear(14, 18, 14), 8, 16), shaft(16, 28)], about: [0, -13] };
  },
  component: () => ({
    before: [base(5)],
    after: [
      base(5),
      upright('metal', circle([0, 0], 12), 5, 21),
      upright('metal', circle([0, 0], 4), 21, 23),
      upright('metal', circle([0, 0], 1.8), 23, 31),
    ],
    about: [0, -9],
  }),
  import: () => ({ before: file([0, 0, 8]), after: bracket('a'), about: [0, -8], text: { on: 'before', text: 'STEP', at: [0, -2] } }),
  place: () => {
    const chassis = upright('b', rect(-23, -11, 23, 11), 0, 4);
    const spot = moved(rect(-7, -7, 7, 7), 12);
    return {
      before: [chassis, line('guide', ...[...spot, spot[0]!].map(([x, y]): Vec3 => [x, y, 4.2])), { arrow: [12, 0], from: 19, to: 6 }, upright('a', spot, 21, 32)],
      after: [chassis, upright('a', spot, 4, 15)],
      about: [0, -6],
    };
  },
  joint: () => {
    const pin = upright('metal', circle([-13, 0], 2), 10, 12);
    const swing = arc([-13, 0], 31, 14, 62, 10).map(([x, y]): Vec3 => [x, y, 5]);
    return { before: [link('b', 0, 0, 5), link('a', 0, 5, 10), pin], after: [link('b', 0, 0, 5), line('guide', ...swing), link('a', 72, 5, 10), pin], about: [-3, 0] };
  },
  interface: () => {
    const wall = (x: number): Prism => ({ role: 'b', axis: 0, outline: rect(-13, 0, 13, 24), from: x - 4, to: x });
    const holes = (x: number): Solid[] => SHARED.map((pocket) => ({ role: 'a', pocket: circle(pocket, 2.6), axis: 0, top: x, floor: x - 4 }));
    const links = SHARED.map(([y, z]) => line('guide', [-10, y, z], [10, y, z]));
    return { before: [wall(-10), wall(14)], after: [wall(-10), ...holes(-10), ...links, wall(14), ...holes(14)], about: [0, -11] };
  },
  skeleton: () => ({
    before: [wheel(-17, -6, 14), wheel(12, 5, 3)],
    after: [
      line('guide', [-15, 0, 8], [15, 0, 8]),
      ...WHEELS.flatMap((x): Solid[] => [line('arrow', [x, -15, 8], [x, -4, 8]), wheel(x, 0, 8), line('arrow', [x, 4, 8], [x, 15, 8])]),
    ],
    about: [0, -8],
  }),
  guides: () => {
    const car = WHEELS.map((x) => wheel(x, 0, 8));
    return {
      before: [...WHEELS.map((x) => line('guide', [x, -19, 8], [x, 19, 8])), ...car, line('guide', [-27, 0, 8], [27, 0, 8]), line('guide', [0, 0, 0], [0, 0, 24])],
      after: [...car],
      about: [0, -8],
    };
  },
  interference: () => {
    const one = upright('b', rect(-20, -9, 5, 9), 0, 13);
    const other = (role: Role) => upright(role, rect(-5, -9, 20, 9), 6, 19);
    return { before: [one, other('b')], after: [one, upright('clash', rect(-5, -9, 5, 9), 6, 13), other('ghost')], about: [0, -9] };
  },
  explode: () => {
    const stack = (apart: number): Solid[] => {
      const level = (at: number) => at * apart;
      return [
        upright('b', rect(-15, -15, 15, 15), level(-1), 5 + level(-1)),
        ...(apart > 0 ? [line('guide', [0, 0, 5 + level(-1)], [0, 0, 5])] : []),
        upright('metal', circle([0, 0], 9), 5, 10),
        ...(apart > 0 ? [line('guide', [0, 0, 10], [0, 0, 10 + level(1)])] : []),
        upright('a', rect(-15, -15, 15, 15), 10 + level(1), 14 + level(1)),
      ];
    };
    return { before: stack(0), after: stack(12), about: [0, -7] };
  },
  optimize: () => {
    // A round top that sags, and a corner where the part breaks: both are mended.
    const wide = (role: Role, pocket: Point[]): Solid => ({ role, pocket, axis: 0, top: -6, floor: -13, through: true });
    const root = arc([1, 14.5], 7, 270, 180, 8);
    return {
      before: [bed(), ...bracket('b', [0, 0], 1.5, 29), wide('b', circle([0, 18.5], 5)), ...[-2.5, 0, 2.5].map((y) => line('guide', [-6, y, 14], [-6, y, 23]))],
      after: [
        bed(),
        ...bracket('b', [0, 0], 1.5, 29),
        wide('a', [...arc([0, 18.5], 5, 135, 405, 18), [0, 18.5 + 5 * Math.SQRT2]]),
        along('a', [[-6, 7.5], ...root], -9, 9),
        ...tick([15, -12, 26]),
      ],
      about: [0, -8],
    };
  },
  orient: () => ({
    before: [bed(), along('b', moved(HANGER, 0, 1.5), -5, 5), ...[3, 7, 11].map((x) => line('guide', [x, 5, 1.5], [x, 5, 15.5]))],
    after: [bed(), upright('a', LAID, 1.5, 11.5)],
    about: [0, -3],
  }),
  split: () => ({
    before: [bed(16), upright('b', rect(-30, -6, 30, 6), 1.5, 10)],
    after: [
      bed(16),
      upright('b', rect(-15, -14, 11, -2), 1.5, 10),
      across('key', -8, 6, 2, 11, 16),
      upright('a', rect(-15, 2, 11, 14), 1.5, 10),
      { role: 'a', pocket: circle([8, 6], 2.2), axis: 0, top: 11, floor: 5 },
    ],
    about: [0, -4],
  }),
  plate: () => {
    const [post, block, ring] = [circle([0, 0], 7), rect(-8, -7, 8, 7), rect(-7, -12, 7, 12)];
    return {
      before: [upright('b', moved(post, -14, -4), 6, 16), upright('b', moved(ring, 17, -15), 8, 16), upright('b', moved(block, 8, 20), 0, 12)],
      after: [bed(), upright('a', moved(post, -11, -11), 1.5, 11.5), upright('a', moved(ring, 11, -6), 1.5, 9.5), upright('a', moved(block, -10, 9), 1.5, 13.5)],
      about: [0, -4],
    };
  },
  export: () => ({ before: bracket('b'), after: file([0, 0, 8]), about: [0, -8], text: { on: 'after', text: '3MF', at: [0, -2] } }),
  open: () => ({
    before: [bed(), ...bracket('b', [0, 0], 1.5)],
    after: [
      bed(),
      ...Array.from({ length: 8 }, (_, i): Prism => upright('a', i < 3 ? rect(-13, -9, 13, 9) : rect(-13, -9, -6, 9), 1.5 + i * 2.25, 3.75 + i * 2.25)),
    ],
    about: [0, -3],
  }),
  print: () => ({
    before: [bed(), ...bracket('b', [0, 0], 1.5)],
    after: [
      bed(),
      ...Array.from({ length: 5 }, (_, i): Prism => upright('a', i < 3 ? rect(-13, -9, 13, 9) : rect(-13, -9, -6, 9), 1.5 + i * 2.25, 3.75 + i * 2.25)),
      // The nozzle lays the next line.
      upright('b', circle([-9.5, 0], 1.2), 13.5, 17, circle([-9.5, 0], 4)),
      upright('b', circle([-9.5, 0], 4), 17, 25),
    ],
    about: [0, -3],
  }),
  mark: () => ({ before: [bed(), ...bracket('b', [0, 0], 1.5)], after: [bed(), ...bracket('b', [0, 0], 1.5), ...tick([16, -10, 24])], about: [0, -3] }),
  report: () => {
    const block = base(12, 16);
    const hole: Solid = { role: 'b', pocket: circle([0, 0], 6.4), top: 12, floor: 0 };
    const peg = (z: number): Solid => upright('a', circle([0, 0], 5.6), z, z + 13);
    return { before: [block, hole, { arrow: [0, 0], from: 22, to: 13 }, peg(23)], after: [block, hole, peg(12), ...tick([18, -14, 22])], about: [0, -11] };
  },
  mass: () => ({
    before: bracket('b', [0, 0], 7),
    after: [
      upright('bed', rect(-17, -15, 17, 15), -6, 3),
      upright('metal', rect(-15, -13, 15, 13), 4, 6),
      ...bracket('b', [0, 0], 6),
      { role: 'paper', sign: LABEL, at: [0, 0, 0], filled: true },
      { role: 'ink', sign: [...LABEL, LABEL[0]!], at: [0, 0, 0] },
    ],
    about: [0, -5],
    text: { on: 'after', text: '18 g', at: [23, -21.7] },
  }),
  centre: () => ({
    before: bracket('b'),
    after: [...bracket('ghost'), line('guide', [-3, 0, 6], [-3, 0, 0]), ...centre([-3, 0, 6])],
    about: [0, -8],
  }),
  balance: () => {
    const car = [...WHEELS.map((x) => wheel(x, 12, 8)), upright('b', rect(-24, -8, 24, 8), 7, 10), ...WHEELS.map((x) => wheel(x, -12, 8))];
    const battery = (role: Role, x: number): Solid => upright(role, rect(x - 7, -6, x + 7, 6), 10, 17);
    return { before: [...car, battery('a', -13)], after: [...car, battery('ghost', -13), battery('a', 9), ...centre([2, 0, 25])], about: [0, -10] };
  },
  strength: () => ({ before: beam('b', 0), after: [...beam('a', 11), { arrow: [18, 0], from: 28, to: 12 }], about: [0, -10] }),
  overhang: () => ({ before: cup('b', 'b'), after: cup('mild', 'steep'), about: [0, -12] }),
  compare: () => ({
    before: [...bracket('b', [-12, 12]), ...bracket('b', [12, -12], 0, 25)],
    after: [...bracket('b', [-12, 12]), ...bracket('b', [12, -12]), along('a', rect(-1, 18, 6, 25), -21, -3)],
    about: [0, -8],
  }),
};

/** The page every picture has, in its own units, so all show at one scale. */
const PAGE: Point = [92, 72];

export interface ToolPicture {
  picture: Picture;
  texts: { text: string; transform: string }[];
}

/** What `tool` works on, and what it makes of it. */
export function toolPictures(tool: BarTool): { before: ToolPicture; after: ToolPicture } {
  const { about, text, ...solids } = SCENES[tool]();
  const drawn = (on: 'before' | 'after'): ToolPicture => ({
    picture: picture(solids[on], PAGE, about),
    texts: text?.on === on ? [{ text: text.text, transform: `translate(${text.at.join(' ')})` }] : [],
  });
  return { before: drawn('before'), after: drawn('after') };
}
