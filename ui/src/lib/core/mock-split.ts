// `split_part` in the mocked core (F-803), as crates/acw-tools/src/split.rs
// answers it, with what the window shows of it: a part that is too long for
// its printer prints in pieces, which are parts of their own and follow it.
// The mocked cuts lie at even steps along the longest side, two pieces meet
// with one loose pin, and each piece has its number.
import { MOCK_MODELED } from './mock-lifecycle';
import type { MockBox } from './mock-mesh';
import type { FeatureView, InputValue, PartChecks, PartView, ToolWarning, Vec3, Why } from './types';
import { readable } from '../names.svelte';

/** The tools that are about one part on the plate: a split part has its pieces there. */
const ON_THE_PLATE = ['record_print', 'set_orientation'];

/** The most pieces the mocked core cuts. */
const MOST = 16;

type Refusal = { code: string; message: string; field?: string; part?: string; reference?: string; why?: Why };

const invalid = (part: string, message: string, why?: Why): Refusal => ({ code: 'INVALID_INPUT', message, field: 'part', part, ...(why && { why }) });

/** Why `tool` cannot run on a split part or on a piece of one, or `null` when it can. */
export function mockOfThePieces(tool: string, args: Record<string, unknown>, parts: PartView[]): Refusal | null {
  const part = parts.find(({ id }) => id === (tool === 'mirror_part' ? args.of : args.part));
  if (part?.printed_as && ON_THE_PLATE.includes(tool)) {
    return invalid(part.id, `${part.id} is printed in pieces: name one of ${part.printed_as.join(', ')}`, { kind: 'in_pieces', pieces: part.printed_as });
  }
  if (part?.piece && ['delete_part', 'mirror_part', 'place_part', 'split_part'].includes(tool)) {
    const { of } = part.piece;
    return { ...invalid(part.id, `${part.id} is a piece of ${of}: name ${of}`, { kind: 'piece_of', whole: of }), reference: of };
  }
  return null;
}

/** The part of the box of `part` that the piece `number` of `count` fills, with the side it was cut across. */
export function mockSlice({ min, max }: Pick<MockBox, 'min' | 'max'>, number: number, count: number): { min: Vec3; max: Vec3 } {
  const size = max.map((v, i) => v - min[i]!);
  const along = size.indexOf(Math.max(...size));
  const at = (share: number) => min[along]! + (size[along]! * share) / count;
  const end = (corner: Vec3, share: number) => corner.map((v, i) => (i === along ? at(share) : v)) as unknown as Vec3;
  return { min: end(min, number - 1), max: end(max, number) };
}

interface Split {
  parts: PartView[];
  measure: Record<string, unknown>;
  warnings: ToolWarning[];
}

/** `split_part`: the part `box` large cut into the fewest pieces that are at most `most_mm` long, or, with no cuts, whole again. */
export function mockSplit(args: Record<string, unknown>, parts: PartView[], box: MockBox | undefined, most_mm: number | null): Split | Refusal {
  const { part: id, cuts } = args as { part: string; cuts?: { id: string; across: string }[] };
  const whole = parts.find((part) => part.id === id);
  if (!whole) return { code: 'INVALID_INPUT', message: `there is no part "${id}"`, field: 'part' };
  const others = parts.filter(({ piece }) => piece?.of !== id);
  const { printed_as: _, ...plain } = whole;
  if (cuts?.length === 0) {
    return { parts: others.map((part) => (part === whole ? plain : part)), measure: { part: id, pieces: [], cuts: [], joints: [] }, warnings: [] };
  }
  if (!box) return invalid(id, `${id} has no body to cut yet`);
  if (most_mm === null) return { code: 'INVALID_INPUT', message: `${id} is made for no printer yet`, field: 'part', part: id };
  const size = box.max.map((v, i) => v - box.min[i]!);
  const [long, along] = [Math.max(...size), size.indexOf(Math.max(...size))];
  const count = cuts ? cuts.length + 1 : Math.ceil(long / most_mm - 1e-9);
  if (count < 2) return invalid(id, `${id} has a way to lie on the plate in one piece`, { kind: 'fits_whole' });
  if (count > MOST) return invalid(id, `no cut leaves ${id} in pieces that fit and hold together`, { kind: 'no_cut' });
  const intent = { text: 'Printed in pieces that fit the plate', author: 'user' as const, at: '2026-12-30T09:00:00Z' };
  const own = (feature: string, kind: string, inputs: Record<string, InputValue>): FeatureView => ({
    id: feature,
    name: readable(feature),
    kind,
    suppressed: false,
    inputs: { id: feature, ...inputs },
    settable: true,
    sizes: [],
    gist: null,
    worked: [],
    intent,
  });
  const fresh = (part: string, name: string, piece: PartView['piece'], features: FeatureView[]): PartView => {
    const was = parts.find((one) => one.id === part);
    return { id: part, name: was?.name ?? `${whole.name} ${name}`, bought: false, made_for: whole.made_for, weight: null, lifecycle: MOCK_MODELED, aliases: {}, features, prints: was?.prints ?? [], fits_off: [], piece: piece! };
  };
  const numbers = Array.from({ length: count }, (_, i) => i + 1);
  const pieces = numbers.map((number) => {
    const text = own('piece_number', 'text', { text: String(number), style: 'engraved', height_mm: 8, depth_mm: 0.6 });
    const holes = [number - 1, number].filter((n) => n >= 1 && n < count).map((n) => own(`${id}_joint_${n}_${n + 1}_holes_${n === number ? 'a' : 'b'}`, 'alignment_hole', { diameter_mm: 4, depth_mm: 6 }));
    return fresh(`${id}_${number}`, String(number), { of: id, number }, [...holes, text]);
  });
  const pins = numbers.slice(1).map((n) => {
    const outline = { rect: { length_mm: 4, width_mm: 4 } };
    return fresh(`${id}_joint_${n - 1}_${n}_pin`, `pin ${n - 1}-${n}`, { of: id }, [own('outline', 'sketch', { on: { plane: 'XY' }, entities: [outline] }), own('body', 'extrude', { profile: 'outline', distance_mm: 12, operation: 'new' })]);
  });
  const length = Math.round((long / count) * 1e3) / 1e3;
  const laid = size.map((v, i) => (i === along ? length : v));
  const fits = most_mm === null || length <= most_mm;
  return {
    parts: [...others.map((part) => (part === whole ? { ...plain, printed_as: pieces.map((piece) => piece.id) } : part)), ...pieces, ...pins],
    measure: {
      part: id,
      pieces: pieces.map((piece, i) => ({ part: piece.id, number: i + 1, numbered: 'body.start', size_mm: laid, fits })),
      cuts: numbers.slice(1).map((n) => ({ id: `c${n - 1}`, across: ['X', 'Y', 'Z'][along], at_mm: box.min[along]! + length * (n - 1) })),
      joints: numbers.slice(1).map((n) => ({ cut: `c${n - 1}`, between: [`${id}_${n - 1}`, `${id}_${n}`], kind: 'pins', count: 2 })),
      print: pins.map((pin) => ({ part: pin.id, count: 2 })),
    },
    warnings: [
      ...(whole.made_for?.target?.calibrated === false ? [{ code: 'FIT_UNCALIBRATED', part: `${id}_1`, feature: `${id}_joint_1_2_holes_a`, message: 'sized by a default fit table' }] : []),
      ...(fits ? [] : pieces.map((piece) => ({ code: 'PIECE_TOO_BIG', part: piece.id, message: `${piece.id} is still too big for its printer` }))),
    ],
  };
}

/** The checks of a split part: its pieces have them (`acw-app/src/checks.rs`). */
export function mockChecksInPieces<C extends Omit<PartChecks, 'fits' | 'waiting_corrections' | 'components'>>(checks: C[], parts: PartView[]): C[] {
  return checks.map((row) => {
    const pieces = parts.find(({ id }) => id === row.part)?.printed_as;
    if (!pieces) return row;
    return { ...row, state: 'unchecked', results: [], not_checked: [], accepted: [], worst: null, error: { code: 'in_pieces', detail: `${row.part} is printed in pieces: ${pieces.join(', ')}` } };
  });
}

const ORDER = ['planned', 'modeled', 'checked', 'print_ready', 'printed', 'fit_confirmed'] as const;

/** `parts` with each split one as far as the least of its pieces (`acw_core::lifecycle::of_pieces`). */
export function mockAsFar(parts: PartView[]): PartView[] {
  return parts.map((part) => {
    const pieces = parts.filter((one) => part.printed_as?.includes(one.id));
    if (pieces.length === 0) return part;
    const far = (one: PartView) => ORDER.indexOf(one.lifecycle.status);
    const least = Math.min(...pieces.map(far));
    const behind = pieces.filter((one) => far(one) === least);
    const sum = (count: 'failures' | 'warnings' | 'accepted') => pieces.reduce((all, one) => all + one.lifecycle[count], 0);
    return {
      ...part,
      lifecycle: {
        status: ORDER[least]!,
        failures: sum('failures'),
        warnings: sum('warnings'),
        accepted: sum('accepted'),
        failed: pieces.some((one) => one.lifecycle.failed),
        outdated: pieces.some((one) => one.lifecycle.outdated),
        next: { step: ORDER[least + 1] ?? null, blockers: least === ORDER.length - 1 ? [] : behind.map(({ id }) => ({ kind: 'piece' as const, part: id })) },
      },
    };
  });
}
