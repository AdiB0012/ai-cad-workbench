// The pictures of the calibration's second step (F-501): each piece of the
// fit coupon over the opening it goes into, held as it is tried. They are
// drawn like the coupon, a peg on a round grip and a key on an oblong one,
// but show no measure: only the core knows the sizes (AD-04).
//
// X runs along the plate, from the tight openings to the wide ones, and Y
// from the round holes to the slots. The numbers stand between the two rows.

import { circle, lying, picture, rect, type Picture, type Point, type Prism, type Role } from './isometric';

/** What is tried: the printed peg, the steel pin or the printed key. */
export type Tried = 'peg' | 'steel' | 'key';

/** The stretch of the plate that shows: three columns. */
const PITCH = 13;
const COLUMNS = 3;
const WIDTH = 40;
const THICK = 4;
const HOLES_Y = 7;
const NUMBERS_Y = 18;
const SLOTS_Y = 30;
/** How high the tip hovers over the plate. */
const LIFTED = 14;
const TIP = THICK + LIFTED;
const SHANK = 8;
const GRIP = 12;

const column = (i: number): number => (i + 0.5) * PITCH;

const upright = (role: Role, outline: Point[], from: number, height: number): Prism => ({
  role,
  axis: 2,
  outline,
  from,
  to: from + height,
});

/** A block about `x`, `y`. */
const block = (x: number, y: number, length: number, width: number): Point[] =>
  rect(x - length / 2, y - width / 2, x + length / 2, y + width / 2);

/** All pictures show the plate at one place and scale. */
const PAGE: Point = [74, 76];
const ABOUT: Point = [0, 5];

/** The piece `tried` over one of its openings, where it hides no number. */
export function couponPicture(tried: Tried): Picture {
  const [x, y] = tried === 'key' ? [column(0), SLOTS_Y] : [column(1), HOLES_Y];
  const columns = Array.from({ length: COLUMNS }, (_, i) => column(i));
  const shank = tried === 'key' ? block(x, y, 6, 9) : circle([x, y], 3);
  return picture(
    [
      upright('b', rect(0, 0, COLUMNS * PITCH, WIDTH), 0, THICK),
      ...columns.flatMap((at) =>
        [circle([at, HOLES_Y], 3.4), block(at, SLOTS_Y, 6.8, 10)].map(
          (pocket) => ({ role: 'b', pocket, top: THICK, floor: 0, through: true }) as const,
        ),
      ),
      { arrow: [x, y], from: TIP - 1.5, to: THICK },
      ...(tried === 'steel'
        ? [upright('metal', shank, TIP, SHANK + GRIP + 4)]
        : [
            upright('a', shank, TIP, SHANK),
            upright('a', tried === 'key' ? block(x, y, 14, 20) : circle([x, y], 8), TIP + SHANK, GRIP),
          ]),
    ],
    PAGE,
    ABOUT,
  );
}

/** The numbers of the columns that show, on the plate between the rows. */
export const couponNumbers = (numbers: string[]): { text: string; transform: string }[] =>
  numbers.slice(0, COLUMNS).map((text, i) => ({ text, transform: lying([column(i), NUMBERS_Y + 2, THICK]) }));
