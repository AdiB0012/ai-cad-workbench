// `split_part` in the mocked core (F-803), as crates/acw-tools/src/split.rs
// answers it, with what the window shows of it: a part that is too long for
// its printer prints in pieces, which are parts of their own and follow it.
// Where the call names no cuts they lie at even steps along the longest side,
// two pieces meet with loose pins, and each piece has its number.
import { mockLoosePart, mockSuggested, mockWhyNot } from './mock-joints';
import { MOCK_MODELED } from './mock-lifecycle';
import type { MockBox } from './mock-mesh';
import { resolve } from './mock-model';
import type { CutAt, FeatureView, InputValue, JointKind, ParameterView, PartChecks, PartView, SplitMeasure, SplitMode, SplittingView, SuggestedJoints, ToolWarning, Vec3, Why } from './types';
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

type Box = Pick<MockBox, 'min' | 'max'>;
interface Placed {
  cut: CutAt;
  along: 0 | 1 | 2;
  at: number;
}

const AXES = ['X', 'Y', 'Z'] as const;
const NEAR = 1e-6;

/** The place of each cut, in mm along its axis. */
function placed(cuts: CutAt[], parameters: ParameterView[]): Placed[] {
  return cuts.map((cut) => ({ cut, along: AXES.indexOf(cut.across) as 0 | 1 | 2, at: resolve(cut.at_mm, parameters) ?? NaN }));
}

/** `box` in pieces: each cut goes through all it meets, whatever side it is kept to. */
function sliced({ min, max }: Box, cuts: Placed[]): Box[] {
  return cuts.reduce<Box[]>(
    (boxes, { along, at }) =>
      boxes.flatMap((box) => {
        if (!(at > box.min[along] + NEAR && at < box.max[along] - NEAR)) return [box];
        const to = (corner: Vec3) => corner.map((v, i) => (i === along ? at : v)) as unknown as Vec3;
        return [{ min: box.min, max: to(box.max) }, { min: to(box.min), max: box.max }];
      }),
    [{ min, max }],
  );
}

/** The part of the box of a split part that its piece `number` fills. */
export const mockSlice = (box: Box, number: number, cuts: CutAt[], parameters: ParameterView[]): Box => sliced(box, placed(cuts, parameters))[number - 1] ?? box;

/** Which pieces of `boxes` meet at a cut, by their place in the list. */
function meetings(boxes: Box[], { along, at }: Placed): [number, number][] {
  const others = [0, 1, 2].filter((i) => i !== along);
  return boxes.flatMap((a, i) =>
    boxes.flatMap((b, j): [number, number][] => {
      const touch = Math.abs(a.max[along] - at) < NEAR && Math.abs(b.min[along] - at) < NEAR;
      return touch && others.every((k) => Math.min(a.max[k]!, b.max[k]!) - Math.max(a.min[k]!, b.min[k]!) > NEAR) ? [[i, j]] : [];
    }),
  );
}

interface Split {
  parts: PartView[];
  measure: Record<string, unknown>;
  warnings: ToolWarning[];
}

/** What a joint of `kind` is in the mocked files: the feature on each side of the cut. */
const holes = (kind: JointKind) => (kind === 'pins' ? 'alignment_hole' : 'split_joint');

/** `split_part`: the part `box` large cut where the call says, or else into the fewest pieces that are at most `most_mm` long, or, with no cuts, whole again. */
export function mockSplit(args: Record<string, unknown>, parts: PartView[], box: MockBox | undefined, most_mm: number | null, parameters: ParameterView[]): Split | Refusal {
  const { part: id, cuts: asked } = args as { part: string; cuts?: CutAt[] };
  const whole = parts.find((part) => part.id === id);
  if (!whole) return { code: 'INVALID_INPUT', message: `there is no part "${id}"`, field: 'part' };
  const others = parts.filter(({ piece }) => piece?.of !== id);
  const { printed_as: _, cuts: __, cuts_picked: ___, ...plain } = whole;
  if (asked?.length === 0) {
    return { parts: others.map((part) => (part === whole ? plain : part)), measure: { part: id, pieces: [], cuts: [], joints: [] }, warnings: [] };
  }
  if (!box) return invalid(id, `${id} has no body to cut yet`);
  if (most_mm === null) return { code: 'INVALID_INPUT', message: `${id} is made for no printer yet`, field: 'part', part: id };
  const size = box.max.map((v, i) => v - box.min[i]!);
  const [long, along] = [Math.max(...size), size.indexOf(Math.max(...size)) as 0 | 1 | 2];
  const fewest = Math.ceil(long / most_mm - 1e-9);
  if (!asked && fewest < 2) return invalid(id, `${id} has a way to lie on the plate in one piece`, { kind: 'fits_whole' });
  if (!asked && fewest > MOST) return invalid(id, `no cut leaves ${id} in pieces that fit and hold together`, { kind: 'no_cut' });
  const even = (n: number) => Math.round((box.min[along] + (long * n) / fewest) * 1e3) / 1e3;
  const cuts = asked ?? Array.from({ length: fewest - 1 }, (_, n): CutAt => ({ id: `c${n + 1}`, across: AXES[along], at_mm: even(n + 1) }));
  const places = placed(cuts, parameters);
  const outside = places.findIndex((place) => !(place.at > box.min[place.along] && place.at < box.max[place.along]));
  if (outside >= 0) return { ...invalid(id, `the cut ${cuts[outside]!.id} meets nothing of the part there`, { kind: 'cut_misses' }), field: `cuts[${outside}].at_mm` };
  const unfit = cuts.findIndex(({ joint }) => joint && mockWhyNot(joint) !== null);
  if (unfit >= 0) return { ...invalid(id, mockWhyNot(cuts[unfit]!.joint!)!), field: `cuts[${unfit}].joint` };
  const boxes = sliced(box, places);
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
  const joints = places.flatMap((place) =>
    meetings(boxes, place).map(([a, b]) => {
      const kind = place.cut.joint ?? 'pins';
      return { id: `${id}_joint_${a + 1}_${b + 1}`, cut: place.cut.id, a, b, kind, count: place.cut.count ?? 2, loose: mockLoosePart[kind] ?? null };
    }),
  );
  const pieces = boxes.map((_, i) => {
    const text = own('piece_number', 'text', { text: String(i + 1), style: 'engraved', height_mm: 8, depth_mm: 0.6 });
    const ends = joints.filter(({ a, b }) => a === i || b === i).map((joint) => own(`${joint.id}_holes_${joint.a === i ? 'a' : 'b'}`, holes(joint.kind), { diameter_mm: 4, depth_mm: 6 }));
    return fresh(`${id}_${i + 1}`, String(i + 1), { of: id, number: i + 1 }, [...ends, text]);
  });
  const loose = joints.filter((joint) => joint.loose !== null);
  const pins = loose.map((joint) => {
    const outline = { rect: { length_mm: 4, width_mm: 4 } };
    return fresh(`${joint.id}_${joint.loose}`, `${joint.loose} ${joint.a + 1}-${joint.b + 1}`, { of: id }, [own('outline', 'sketch', { on: { plane: 'XY' }, entities: [outline] }), own('body', 'extrude', { profile: 'outline', distance_mm: 12, operation: 'new' })]);
  });
  const sizes = boxes.map(({ min, max }) => max.map((v, i) => Math.round((v - min[i]!) * 1e3) / 1e3));
  const fits = sizes.map((size) => Math.max(...size) <= most_mm);
  return {
    parts: [...others.map((part) => (part === whole ? { ...plain, printed_as: pieces.map((piece) => piece.id), cuts, ...(asked && { cuts_picked: true }) } : part)), ...pieces, ...pins],
    measure: {
      part: id,
      pieces: pieces.map((piece, i) => ({ part: piece.id, number: i + 1, numbered: 'body.start', size_mm: sizes[i], fits: fits[i] })),
      cuts: places.map(({ cut, at }) => ({ id: cut.id, across: cut.across, at_mm: at, ...(cut.within && { within: cut.within }) })),
      joints: joints.map(({ cut, a, b, kind, count }) => ({ cut, between: [pieces[a]!.id, pieces[b]!.id], kind, count })),
      print: loose.map((joint, i) => ({ part: pins[i]!.id, count: joint.count })),
    },
    warnings: [
      ...(whole.made_for?.target?.calibrated === false ? [{ code: 'FIT_UNCALIBRATED', part: `${id}_1`, feature: `${id}_joint_1_2_holes_a`, message: 'sized by a default fit table' }] : []),
      ...pieces.filter((_, i) => !fits[i]).map((piece) => ({ code: 'PIECE_TOO_BIG', part: piece.id, message: `${piece.id} is still too big for its printer` })),
    ],
  };
}

/** `split_joints`: every kind of joint for the cut `cut` of `part`, once it is split so (`CommandPath::joints_at_cut`). */
export function mockJointsAt(joints: SplitMeasure['joints'], cut: string, comesApart: boolean | null): SuggestedJoints | null {
  const there = joints.find((joint) => joint.cut === cut);
  const face = (part: string) => ({ part, face: `cut_piece[${cut}].face` });
  return there ? { ...mockSuggested(comesApart ?? undefined), between: [face(there.between[0]), face(there.between[1])] } : null;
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

/** Whether what prints for `part` is too big for its printer, and what tells this state of it from another; `null` while the checks do not know. */
function fitOf(part: PartView, checks: PartChecks[]): { tooBig: boolean; state: string } | null {
  const printer = part.made_for?.target?.printer.id;
  if (!printer) return null;
  const rows = (part.printed_as ?? [part.id]).map((id) => checks.find((row) => row.part === id));
  const sizes = rows.map((row) => (row?.state === 'checked' ? row.results.find(({ check }) => check === 'build_volume') : undefined));
  if (sizes.some((size) => !size)) return null;
  const tooBig = sizes.map((size, i) => size!.status === 'fail' && !rows[i]!.orientation.ways.some((way) => way.fits));
  if (rows.some((row, i) => sizes[i]!.status === 'fail' && row!.orientation.scoring)) return null;
  return { tooBig: tooBig.includes(true), state: JSON.stringify([printer, ...sizes.map((size) => size!.size_mm ?? null)]) };
}

/** What the core does with a part that is too big for its printer (F-804), as crates/acw-app/src/splitting.rs has it. */
export class MockSplitting {
  private mode: SplitMode = 'ask';
  private offer: (NonNullable<SplittingView['offer']> & { state: string }) | null = null;
  private opened: { folder: string; revision: number } | null = null;
  private atWork = false;
  private seen = new Map<string, { split: boolean; tooBig: boolean }>();
  private declined = new Set<string>();
  private tried = new Set<string>();

  view(): SplittingView {
    return { mode: this.mode, offer: this.offer && { part: this.offer.part, by_itself: this.offer.by_itself } };
  }

  /** Looks at the parts as the window is about to show them. */
  follow(project: { folder: string; revision: number; replayed: boolean } | null, free: boolean, parts: PartView[], checks: PartChecks[]): void {
    this.offer = null;
    if (!project || this.opened?.folder !== project.folder) {
      this.opened = project;
      this.atWork = false;
      this.seen.clear();
      this.declined.clear();
      this.tried.clear();
    }
    if (!project) return;
    this.atWork ||= project.revision !== this.opened!.revision;
    for (const part of parts.filter(({ piece }) => piece === undefined)) {
      const split = (part.printed_as?.length ?? 0) > 0;
      const seen = this.seen.get(part.id) ?? { split, tooBig: false };
      if (seen.split && !split) this.declined.add(part.id);
      this.seen.set(part.id, { ...seen, split });
      const fit = fitOf(part, checks);
      if (!fit) continue;
      const key = `${part.id} ${fit.state}`;
      if (!fit.tooBig) this.declined.delete(part.id);
      else if (!seen.tooBig && this.tried.has(key)) {
        if (project.replayed) this.declined.add(part.id);
        else this.tried.delete(key);
      }
      this.seen.set(part.id, { split, tooBig: fit.tooBig });
      if (!fit.tooBig || this.declined.has(part.id) || !free || this.mode === 'off' || this.offer) continue;
      this.offer = { part: part.id, by_itself: this.mode === 'auto' && this.atWork && !this.tried.has(key) && !part.cuts_picked, state: key };
    }
  }

  /** Notes that `part` is split now. */
  starts(part: string): void {
    if (this.offer?.part === part) this.tried.add(this.offer.state);
  }

  decline(): void {
    if (this.offer) this.declined.add(this.offer.part);
    this.offer = null;
  }

  pick(mode: SplitMode): void {
    this.mode = mode;
    this.declined.clear();
    this.tried.clear();
    this.atWork = true;
  }
}
