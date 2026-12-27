// Test pieces in the mocked core (F-513): what a small block round a hole or
// a joint shows, as `crates/acw-tools/src/test_piece.rs` finds it. The other
// side of a joint goes by its type, its end and its size alone; the names
// that `add_joint` gives are the core's to read. No block is cut: each has a
// picture the core drew of a plate, and a size that stands for one.
import type { MockPoint } from './mock-calibration';
import drawn from './mock-pictures.json';
import type { FeatureView, PartView, SideId, TestPieceChoice, TestPieceView } from './types';

/** The two ends of a joint, the one that goes in first. */
const ENDS: [string, string][] = [
  ['pin', 'hole'],
  ['tail', 'slot'],
  ['hook', 'catch'],
  ['plug', 'socket'],
];

/** What the two sides of a joint have in common. */
const ALIKE = ['diameter_mm', 'width_mm', 'depth_mm', 'shape'];

/** The size of a block, and what one weighs in grams. */
const BLOCK_MM: [number, number, number] = [32.1, 32.1, 10];
const BLOCK_G = 2.6;

export interface MockTrial {
  sides: SideId[];
  tried: { part: string; point: MockPoint }[];
  others: SideId[];
  left_out: SideId | null;
}

/** Whether `a` and `b` are the two sides of one joint. */
function goTogether(a: FeatureView, b: FeatureView): boolean {
  return (
    a.kind === b.kind &&
    ENDS.some((ends) => ends.includes(String(a.inputs.end)) && ends.includes(String(b.inputs.end)) && a.inputs.end !== b.inputs.end) &&
    ALIKE.every((field) => JSON.stringify(a.inputs[field]) === JSON.stringify(b.inputs[field]))
  );
}

/** What the test piece of `choice` is made of, or why there is none. */
export function mockTrial(choice: TestPieceChoice, parts: PartView[], pointsOf: (part: PartView) => MockPoint[]): MockTrial | { field: string; why: string } {
  const part = parts.find((p) => p.id === choice.part);
  if (!part) return { field: 'part', why: `there is no part "${choice.part}"` };
  const feature = part.features.find((f) => f.id === choice.feature);
  if (!feature) return { field: 'feature', why: `part "${part.id}" has no feature "${choice.feature}"` };
  const others = parts.flatMap((p) => p.features.filter((f) => !f.suppressed && goTogether(feature, f)).map((f): SideId => ({ part: p.id, feature: f.id })));
  const wanted = choice.with;
  const other = wanted ? others.find((side) => side.part === wanted.part && side.feature === wanted.feature) : others[0];
  if (wanted && !other) return { field: 'with', why: `${wanted.feature} of part "${wanted.part}" is not the other side of ${feature.id}: it is of another type or size` };
  const here = part.made_for?.name;
  const apart = other !== undefined && parts.find((p) => p.id === other.part)?.made_for?.name !== here;
  const sides = [{ part: part.id, feature: feature.id }, ...(other && !apart ? [other] : [])];
  const tried = sides.flatMap((side) =>
    pointsOf(parts.find((p) => p.id === side.part) as PartView)
      .filter((point) => point.feature === side.feature)
      .map((point) => ({ part: side.part, point })),
  );
  if (tried.length === 0) return { field: 'feature', why: `nothing of ${feature.id} shows a fit: a test piece is of a hole, a bearing's seat, a nut's pocket, a gear's bore or a joint` };
  return { sides, tried, others, left_out: other && apart ? other : null };
}

/** What the blocks weigh, for the made-up time they take to print. */
export const mockBlockMass = (piece: TestPieceView): number => BLOCK_G * piece.blocks.length;

/** The test piece as the window shows it. */
export function mockTestPiece({ sides, tried, others, left_out }: MockTrial, made_for: string): TestPieceView {
  return {
    blocks: sides.map(({ part, feature }) => ({ part, feature, size_mm: BLOCK_MM, png: drawn.isometric })),
    tries: tried.map(({ part, point }) => ({ part, feature: point.feature, kind: point.kind, size: point.size, drawn_mm: point.drawn_mm })),
    others,
    left_out,
    made_for,
    supports: false,
    error: null,
  };
}
