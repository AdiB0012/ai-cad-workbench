// `mirror_part` in the mocked core (F-101, F-111), as crates/acw-tools/src/mirrored.rs
// answers it, with what the window shows of it: a part that has the features
// of another one, with texts of its own, stands where the mirror image does,
// and takes no change itself. The mocked box is mirrored in Y.
import { across, type MockLayout, type Refused } from './mock-assembly';
import type { FeatureView, InputValue, ParameterView, PartView, ToolWarning, Why } from './types';

/** Whose image each mirrored part is, as its file keeps it, by its id. */
export type MockLinks = Record<string, { of: string; texts: Record<string, string> }>;

/** The tools that change what a mirrored part has for itself. */
const OF_ITS_OWN = ['accept_warning', 'create_part', 'delete_part', 'mirror_part', 'place_part', 'print_with_supports', 'record_print', 'record_test_piece', 'report_failure', 'report_fit', 'propose_fit_correction', 'set_name', 'set_orientation', 'set_target'];

type Refusal = Refused & { why?: Why };

/** Why `tool` cannot run on a part that follows another one, or `null` when it can. */
export function mockLeavesAlone(tool: string, args: Record<string, unknown>, parts: PartView[]): Refusal | null {
  if (OF_ITS_OWN.includes(tool) && (tool !== 'set_name' || args.id === undefined)) return null;
  const part = parts.find(({ id }) => id === args.part);
  if (!part?.follows) return null;
  const message = `${part.id} is the mirror image of ${part.follows} and follows it: make the change in ${part.follows}`;
  return { code: 'INVALID_INPUT', message, field: 'part', part: part.id, reference: part.follows, why: { kind: 'follows', original: part.follows } };
}

/** `parts` with what each mirrored one takes from its original. */
export function mockFollowed(parts: PartView[], links: MockLinks = {}): PartView[] {
  if (!parts.some(({ follows }) => follows)) return parts;
  return parts.map((part) => {
    const [link, original] = [links[part.id], parts.find(({ id }) => id === part.follows)];
    if (!link || !original) return part;
    const features = original.features.map((feature): FeatureView => {
      const said = feature.kind === 'text' ? link.texts[feature.id] : undefined;
      return { ...feature, settable: false, sizes: [], ...(said !== undefined && { inputs: { ...feature.inputs, text: said } }) };
    });
    const bought = original.not_printed && { not_printed: true };
    return { ...part, aliases: original.aliases, features, ...bought, ...(part.made_for?.own ? {} : { made_for: original.made_for }) };
  });
}

/** The fields that hold points on the axes of a face or a plane. */
const POINTS = ['at_mm', 'centre_mm'];

/** `part` as the boxes draw it: mirrored in Y when it follows another one. */
export function mockMirrored(part: PartView): PartView {
  if (!part.follows) return part;
  const flip = (value: InputValue): InputValue => {
    if (Array.isArray(value)) return value.map(flip);
    if (typeof value !== 'object' || value === null) return value;
    return Object.fromEntries(Object.entries(value).map(([key, inner]) => [key, POINTS.includes(key) && Array.isArray(inner) ? inner.map((v, i) => (i === 1 && typeof v === 'number' ? 0 - v : v)) : flip(inner)]));
  };
  return { ...part, features: part.features.map((f) => ({ ...f, inputs: flip(f.inputs) as FeatureView['inputs'] })) };
}

interface Mirrored {
  parts: PartView[];
  links: MockLinks;
  layout: MockLayout;
  measure: Record<string, unknown>;
  warnings: ToolWarning[];
}

/** `mirror_part`: a new part, `make`, or one that follows `of` already, or, without `of`, one that follows none from now on. */
export function mockMirror(
  args: Record<string, unknown>,
  { parts, links, layout, parameters }: { parts: PartView[]; links: MockLinks; layout: MockLayout; parameters: ParameterView[] },
  make: () => PartView,
): Mirrored | Refusal {
  const { part: id, of, across: plane, texts } = args as { part: string; of?: string; across?: string; texts?: { id: string; text: string }[] };
  const was = parts.find((part) => part.id === id);
  if (of === undefined) {
    if (!was?.follows) return { code: 'INVALID_INPUT', message: `${id} follows no other part`, field: 'of' };
    const { follows: _, ...own } = was;
    const { [id]: __, ...left } = links;
    const freed = { ...own, features: own.features.map((f) => ({ ...f, settable: true })) };
    return { parts: parts.map((part) => (part === was ? freed : part)), links: left, layout, measure: { part: id, places: [] }, warnings: [] };
  }
  const original = parts.find((part) => part.id === of);
  if (!original) return { code: 'INVALID_INPUT', message: `there is no part "${of}"`, field: 'of' };
  if (was && was.follows !== of) return { code: 'INVALID_INPUT', message: `there is a part "${id}" already, with features of its own`, field: 'part' };
  const name = plane ?? 'XZ';
  if (!across(name, layout, parameters)) return { code: 'REF_NOT_FOUND', message: `the skeleton has no "${name}" to mirror across`, field: 'across', reference: name };
  const link = { of, texts: texts ? Object.fromEntries(texts.map((one) => [one.id, one.text])) : (links[id]?.texts ?? {}) };
  const places = { ...layout.places };
  if (!was || plane !== undefined) {
    for (const [place, stood] of Object.entries(layout.places)) {
      if (stood.part !== of || (stood.input.on as { mirrored?: string }).mirrored !== undefined) continue;
      const there = Object.entries(places).find(([, at]) => (at.input.on as { mirrored?: string }).mirrored === place)?.[0];
      let free = id;
      for (let n = 2; places[free]; n += 1) free = `${id}_${n}`;
      places[there ?? free] = { part: id, input: { on: { mirrored: place, across: name, plane: 'XZ' } }, intent: null };
    }
  }
  const made = mockFollowed(was ? parts : [...parts, { ...make(), follows: of }], { ...links, [id]: link });
  const says = made.find((part) => part.id === id)!.features.filter((f) => f.kind === 'text' && !f.suppressed);
  const same = says.filter((f) => link.texts[f.id] === undefined);
  return {
    parts: made,
    links: { ...links, [id]: link },
    layout: { ...layout, places },
    measure: { part: id, follows: of, plane: 'XZ', places: Object.keys(places).filter((place) => places[place]!.part === id) },
    warnings: same.map((f) => ({ code: 'TEXT_NOT_MIRRORED', part: id, feature: f.id, message: `${f.id} says the same on ${of} and on ${id}` })),
  };
}
