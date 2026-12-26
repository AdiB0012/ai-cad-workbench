// The joints of the mocked core (F-507). What it says of a cut was recorded
// from the core's own answer for two plates of 60 x 80 x 5 mm that meet on
// their long side, made for PLA on a P1S. Every cut of the mock is that one:
// it is test data, no geometry (AD-04).
import type { AddedJoint, JointKind, JointOption, JointSide, NeedsSupport, SuggestedJoints } from './types';

type Facts = Omit<JointOption, 'kind' | 'fits' | 'recommended'>;
/** A piece that needs support for a joint, and none with its other side on the plate. */
const turned = (piece: JointSide, why: NeedsSupport['why']): NeedsSupport => ({ piece, why, turn_over: true });
const glued = { comes_apart: false, glue: 'needed', screws: false, avoid: false } as const;
const loose = { comes_apart: true, glue: 'none', screws: false, avoid: false } as const;

const ON_A_PLATE: Record<JointKind, Facts> = {
  screw_flange: { ...loose, strength: 3, screws: true, count: 2, adds_mm: 2, needs_support: [], needs_support_flipped: [turned('a', 'below'), turned('b', 'below')], widest_screw: 'M4' },
  pins: { ...glued, strength: 2, count: 2, adds_mm: 0, needs_support: [] },
  glue_tabs: { ...glued, strength: 2, count: 2, adds_mm: 10, needs_support: [{ piece: 'a', why: 'over' }], needs_support_flipped: [{ piece: 'a', why: 'below' }] },
  lap: { ...glued, strength: 3, count: 1, adds_mm: 15, needs_support: [turned('a', 'over')], needs_support_flipped: [turned('b', 'over')] },
  scarf: { ...glued, strength: 3, count: 1, adds_mm: 10.45, needs_support: [turned('a', 'over')], needs_support_flipped: [turned('b', 'over')] },
  finger: { ...glued, strength: 2, count: 6, adds_mm: 6, needs_support: [] },
  puzzle: { ...loose, strength: 1, glue: 'for_strength', count: 2, adds_mm: 12.326, needs_support: [] },
  bow_tie: { ...loose, strength: 1, glue: 'for_strength', count: 2, adds_mm: 0, needs_support: [], needs_support_flipped: [turned('a', 'over'), turned('b', 'over')] },
  dovetail: { ...loose, strength: 2, count: 2, adds_mm: 3, needs_support: [] },
  slide_catch: { ...loose, strength: 2, why_not: 'too_thin', least_mm: 10 },
  v_guide: { ...loose, strength: 1, why_not: 'too_thin', least_mm: 8 },
  tongue_groove: { ...loose, strength: 1, glue: 'for_strength', avoid: true, count: 1, adds_mm: 1.667, needs_support: [{ piece: 'a', why: 'over' }, { piece: 'b', why: 'over' }] },
};

/** What `suggest_joints` measures on the mock's cut. */
export function mockSuggested(comesApart: unknown): SuggestedJoints {
  const best: JointKind = comesApart === false ? 'pins' : 'screw_flange';
  return {
    thickness_mm: 5,
    length_mm: 80,
    in_place: true,
    joints: Object.entries(ON_A_PLATE).map(([kind, facts]) => ({
      kind: kind as JointKind,
      fits: facts.why_not === undefined,
      recommended: kind === best,
      ...facts,
    })),
  };
}

/** The features each side of a joint gets, as the end of their id and their type; the core's own names. */
const ENDS: Partial<Record<JointKind, [[string, string][], [string, string][]]>> = {
  screw_flange: [
    [['head_lugs', 'split_joint'], ['screw_holes', 'hole'], ['cones', 'split_joint']],
    [['insert_lugs', 'split_joint'], ['inserts', 'hole'], ['cone_holes', 'split_joint']],
  ],
  pins: [[['holes_a', 'alignment_pin']], [['holes_b', 'alignment_pin']]],
};

/** The features `add_joint` writes for joint `id`, for piece `a` and for piece `b`, as id and type. */
export function mockJointFeatures(kind: JointKind, id: string): [string, string][][] {
  const ends = ENDS[kind] ?? [[['plug', 'split_joint']], [['socket', 'split_joint']]];
  return ends.map((side) => side.map(([end, type]): [string, string] => [`${id}_${end}`, type]));
}

/** The part of its own that a joint of `kind` brings, by the end of its id. */
export const mockLoosePart: Partial<Record<JointKind, string>> = { bow_tie: 'key', pins: 'pin' };

/** What `add_joint` measures: the joint, and what it takes besides the pieces. */
export function mockAdded(
  kind: JointKind,
  { count, screw, flip }: { count: number | undefined; screw: string; flip: boolean },
  added: AddedJoint['added'],
  loosePart: string | null,
): AddedJoint {
  const facts = ON_A_PLATE[kind];
  const places = count ?? facts.count ?? 1;
  return {
    kind,
    count: places,
    in_place: true,
    adds_mm: facts.adds_mm ?? 0,
    needs_support: (flip ? facts.needs_support_flipped : undefined) ?? facts.needs_support ?? [],
    glue: facts.glue,
    added,
    buy: facts.screws
      ? [
          { what: 'screw', size: `${screw}x10`, count: places },
          { what: 'heat_insert', size: `${screw}x5.7`, count: places },
        ]
      : [],
    print: loosePart === null ? [] : [{ part: loosePart, count: places }],
    fit_sources: ['default:bambu-lab-p1s/pla'],
  };
}

/** Why the mock's cut does not take `kind`, or `null`. */
export function mockWhyNot(kind: JointKind): string | null {
  const { why_not, least_mm } = ON_A_PLATE[kind];
  return why_not === undefined ? null : `a ${kind} needs a cut of at least ${least_mm} mm, and this one is 5 mm thick; suggest_joints lists the kinds that fit this cut`;
}
