// The pictures of the joint picker (F-507): each kind drawn as a small
// isometric view of two pieces of a plate, from a few solids. They show how
// a joint goes together, not its real sizes, which only the core knows
// (AD-04).
//
// X runs across the seam, from piece `a` to piece `b`, Y along it and Z up.

import type { JointKind } from '../core/types';
import { arc, circle, moved, picture, rect, type Picture, type Point, type Prism, type Role, type Solid } from '../isometric';

/** The plate each picture cuts in two: how far a piece reaches, how wide and how thick it is. */
const REACH = 24;
const WIDTH = 40;
const THICK = 9;
/** How far the pieces are drawn apart. */
const APART = 17;
/** How high a piece is lifted that slides in from above. */
const LIFTED = 14;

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
        // The cone that lines the two lugs up.
        { ...round('a', y + 4, thin + 5, 3, 0, 2.4), tip: circle([y + 4, thin + 5], 1) },
      ]),
      plate('b', rect(APART, 0, REACH + APART, WIDTH), 0, thin),
      ...[far, near].map((y) => lug('b', APART, y)),
    ];
  },
  pins: () => {
    const [r, z] = [2.2, THICK / 2];
    return [
      plate('a', rect(-REACH, 0, 0, WIDTH)),
      ...TWO.map((y): Solid => ({ role: 'a', pocket: circle([y, z], r + 0.3), axis: 0, top: 0, floor: -6 })),
      // The pins lie loose between the holes, each on the flat it prints on.
      ...TWO.map((y): Solid => ({ role: 'key', axis: 0, outline: arc([y, z], r, -44, 224, 22), from: 3, to: 13 })),
      plate('b', rect(APART, 0, REACH + APART, WIDTH)),
    ];
  },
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

/** The page every picture has, in its own units, so all show at one scale. */
const PAGE: Point = [96, 70];

/** The kinds with a picture. */
export const PICTURED = Object.keys(SOLIDS) as JointKind[];

/** The picture of `kind`. */
export const jointPicture = (kind: JointKind): Picture => picture(SOLIDS[kind](), PAGE);
