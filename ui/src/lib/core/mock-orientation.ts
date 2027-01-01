// How the mocked core's parts lie on the plate (F-506), as the core's
// orientation.rs gives it. A part is one box, so there are six ways to lay
// it down, one on each side. A box needs no support and comes out smooth on
// every side, so only its height and its long side tell the ways apart; a
// test can make a way worse. The points are stand-ins for those of
// crates/acw-rules/src/orientation.rs, which need the material's strength.
import { mockSide, type MockBox } from './mock-mesh';
import type { Axis, OrientationView, OrientationWay, PartMesh } from './types';

/** How a part was laid down, as its file keeps it. */
export interface Laid {
  face?: string;
  up?: string;
  load?: Axis;
}

/** What a test made of one way to lie, by its face; `hangs` are the faces that hang over then. */
export type WayChange = Partial<OrientationWay> & { hangs?: string[] };

const AS_MODELED = '+Z';
const AXES: readonly Axis[] = ['X', 'Y', 'Z'];
const SIDES = ['start', 'end', 'side[front]', 'side[right]', 'side[back]', 'side[left]'];
/** How many ways the core lists, beside the one as modeled and the one in use (`score_orientations`). */
const SHOWN = 4;
/** The points one way needs over another to be better (crates/acw-checks/src/orientation.rs). */
const BETTER_BY = 1;
/** What push at the top the plate holds a part against, in N, and how strongly, in MPa (crates/acw-rules/data/printability.toml). */
const [PUSH_N, HOLD_MPA] = [0.1, 0.3];

/** How a part lies that nobody laid down and no worker measured. */
export function mockLies(laid: Laid = {}): OrientationView {
  return {
    face: laid.face ?? null,
    up: laid.face ? null : (laid.up ?? AS_MODELED),
    load: laid.load ?? null,
    lost: null,
    ways: [],
    better: false,
    scoring: false,
  };
}

/** What a file or a version is of, beside the shape: how the part lies, and nothing as modeled. */
export function liesKey(laid: Laid = {}): string {
  return laid.face ?? (laid.up === AS_MODELED ? '' : (laid.up ?? ''));
}

const tenths = (share: number) => Math.round(share * 1000) / 10;

/** The way that lies on `face` of a box, which looks along `axis` to `side`. */
function wayOn(box: MockBox, face: string, axis: 0 | 1 | 2, side: 1 | -1, laid: Laid): OrientationWay {
  const length = box.max.map((high, i) => high - box.min[i]!) as [number, number, number];
  const height = length[axis];
  // The turned box: the side that points up changes places with Z.
  const size: [number, number, number] = [...length];
  [size[axis], size[2]] = [size[2], size[axis]];
  const contact = size[0] * size[1];
  const foot = Math.min(size[0], size[1], Math.sqrt(contact));
  const squares = length.reduce((sum, l) => sum + l * l, 0);
  const across = laid.load ? Number(AXES.indexOf(laid.load) === axis) : (height * height) / squares;
  const [support, strength, surface, bed] = [1, 1 / (1 + across), 1, 1 / (1 + height / foot / 5)];
  return {
    face,
    up: `${side === -1 ? '+' : '-'}${AXES[axis]!}`,
    score: tenths(0.4 * support + 0.2 * strength + 0.2 * surface + 0.2 * bed),
    support_score: tenths(support),
    strength_score: tenths(strength),
    surface_score: tenths(surface),
    bed_score: tenths(bed),
    overhang_deg: 0,
    support_mm3: 0,
    contact_mm2: contact,
    holds: 6 * PUSH_N * height <= HOLD_MPA * contact * foot,
    size_mm: size,
    fits: true,
    chosen: false,
  };
}

/** 0 for a way that prints, more for one that does not, as the core orders them. */
const trouble = (way: OrientationWay) => (!way.fits ? 2 : way.holds ? 0 : 1);

/** Whether a part is worth turning from `other` to `way`. */
export function beats(way: OrientationWay, other: OrientationWay): boolean {
  const [a, b] = [trouble(way), trouble(other)];
  return a < b || (a === b && way.score - other.score >= BETTER_BY);
}

/** How a part lies, the size of its box then, and what a test let hang over. */
export interface MockLying {
  view: OrientationView;
  size: number[];
  overhang_deg: number;
  hangs: string[];
}

/** How the part of `box` lies, scored against a printer that takes the boxes `fits` says. */
export function mockLying(box: MockBox, laid: Laid, fits: (size: number[]) => boolean, changes: Record<string, WayChange> = {}): MockLying {
  const view = mockLies(laid);
  const ways = SIDES.map((name) => {
    const face = `${box.feature}.${name}`;
    const [axis, side] = mockSide(box, face)!;
    const way = wayOn(box, face, axis, side, laid);
    const { hangs: _, ...change } = changes[face] ?? {};
    return { ...way, fits: fits(way.size_mm), ...change };
  });
  const chosen = ways.find((way) => (laid.face ? way.face === laid.face : way.up === view.up));
  if (chosen) chosen.chosen = true;
  else view.lost = 'no feature of the part makes it';
  ways.sort(
    (a, b) =>
      trouble(a) - trouble(b) ||
      b.score - a.score ||
      Number(b.up === AS_MODELED) - Number(a.up === AS_MODELED) ||
      a.size_mm[2] - b.size_mm[2] ||
      (a.up! < b.up! ? -1 : 1),
  );
  view.ways = ways.filter((way, i) => i < SHOWN || way.up === AS_MODELED || way.chosen);
  const [best] = view.ways;
  view.better = best !== undefined && (chosen ? beats(best, chosen) : true);
  return {
    view,
    size: chosen?.size_mm ?? [],
    overhang_deg: chosen?.overhang_deg ?? 0,
    hangs: (chosen && changes[chosen.face!]?.hangs) ?? [],
  };
}

/** The way the part prints best, when `now` makes it another than `was` (crates/acw-app/src/target_change.rs). */
export function bestChange(was: OrientationView | undefined, now: OrientationView | undefined): { was: OrientationWay; now: OrientationWay } | null {
  const [before, best] = [was?.ways[0], now?.ways[0]];
  if (!before || !best) return null;
  const same = now!.ways.find((way) => way.face === before.face && way.up === before.up);
  return !same || beats(best, same) ? { was: before, now: best } : null;
}

/** The face of `mesh` a call names, by its own name or an alias, when it is a side of the part's box. */
export function flatFace(mesh: PartMesh | undefined, box: MockBox | undefined, aliases: Record<string, string>, name: string): string | null | undefined {
  const face = aliases[name] ?? name;
  if (!box || !mesh?.bodies.some((body) => !body.standard_part && body.faces.some((names) => names.includes(face)))) return undefined;
  return mockSide(box, face) ? face : null;
}
