// The joints of the mocked core (F-507). What it says of a cut was recorded
// from the core's own answer for two plates of 60 x 80 x 5 mm that meet on
// their long side, made for PLA on a P1S. Every cut of the mock is that one:
// it is test data, no geometry (AD-04).
import type { AddedJoint, JointKind, JointOption, SuggestedJoints } from './types';

type Facts = Omit<JointOption, 'kind' | 'fits' | 'recommended'>;
const glued = { comes_apart: false, glue: 'needed', screws: false, avoid: false } as const;
const loose = { comes_apart: true, glue: 'none', screws: false, avoid: false } as const;

const ON_A_PLATE: Record<JointKind, Facts> = {
  screw_flange: { ...loose, strength: 3, screws: true, count: 2, adds_mm: 4.5 },
  pins: { ...glued, strength: 2, count: 2, adds_mm: 4 },
  glue_tabs: { ...glued, strength: 2, count: 2, adds_mm: 10 },
  lap: { ...glued, strength: 3, count: 1, adds_mm: 15 },
  scarf: { ...glued, strength: 3, count: 1, adds_mm: 11.196 },
  finger: { ...glued, strength: 2, count: 6, adds_mm: 6 },
  puzzle: { ...loose, strength: 1, glue: 'for_strength', count: 2, adds_mm: 12.326 },
  bow_tie: { ...loose, strength: 1, glue: 'for_strength', count: 2, adds_mm: 0 },
  dovetail: { ...loose, strength: 2, count: 2, adds_mm: 3 },
  slide_catch: { ...loose, strength: 2, why_not: 'too_thin', least_mm: 10 },
  v_guide: { ...loose, strength: 1, why_not: 'too_thin', least_mm: 8 },
  tongue_groove: { ...loose, strength: 1, glue: 'for_strength', avoid: true, count: 1, adds_mm: 1.667 },
};

/** What `suggest_joints` measures on the mock's cut. */
export function mockSuggested(comesApart: unknown): SuggestedJoints {
  const best: JointKind = comesApart === false ? 'scarf' : 'screw_flange';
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
    [['head_lugs', 'split_joint'], ['screw_holes', 'hole'], ['pins', 'alignment_pin']],
    [['insert_lugs', 'split_joint'], ['inserts', 'hole'], ['pin_holes', 'alignment_pin']],
  ],
  pins: [[['pins', 'alignment_pin']], [['pin_holes', 'alignment_pin']]],
};

/** The features `add_joint` writes for joint `id`, for piece `a` and for piece `b`, as id and type. */
export function mockJointFeatures(kind: JointKind, id: string): [string, string][][] {
  const ends = ENDS[kind] ?? [[['plug', 'split_joint']], [['socket', 'split_joint']]];
  return ends.map((side) => side.map(([end, type]): [string, string] => [`${id}_${end}`, type]));
}

/** What `add_joint` measures: the joint, and what it takes besides the pieces. */
export function mockAdded(kind: JointKind, count: number | undefined, screw: string, added: AddedJoint['added'], key: string | null): AddedJoint {
  const facts = ON_A_PLATE[kind];
  const places = count ?? facts.count ?? 1;
  return {
    kind,
    count: places,
    in_place: true,
    adds_mm: facts.adds_mm ?? 0,
    glue: facts.glue,
    added,
    buy: facts.screws
      ? [
          { what: 'screw', size: `${screw}x10`, count: places },
          { what: 'heat_insert', size: `${screw}x5.7`, count: places },
        ]
      : [],
    print: key === null ? [] : [{ part: key, count: places }],
    fit_sources: ['default:bambu-lab-p1s/pla'],
  };
}

/** Why the mock's cut does not take `kind`, or `null`. */
export function mockWhyNot(kind: JointKind): string | null {
  const { why_not, least_mm } = ON_A_PLATE[kind];
  return why_not === undefined ? null : `a ${kind} needs a cut of at least ${least_mm} mm, and this one is 5 mm thick; suggest_joints lists the kinds that fit this cut`;
}
