// A part that is the mirror image of another one and follows it (F-101,
// F-111; docs/architecture.md, "Mirrored parts"): what its form starts with,
// the one call of `mirror_part` it makes, and what of the original is picked
// for a click on the image. The core builds the image and finds its place.
import type { EditCall, ElementView, PartMesh, PartView, PlaceView, SelectTarget, Selected } from '../core/types';
import { nameTaken, tidied } from '../names.svelte';
import { freeName } from '../ready';
import { isMade } from '../references';
import { BASE_PLANES, newPart } from './shapes';

/** The words that tell two sides apart, as `acw-tools/src/mirrored.rs` knows them, and the short ones for the corners of a car. */
const SIDES = [
  ['left', 'right'],
  ['l', 'r'],
  ['fl', 'fr'],
  ['rl', 'rr'],
  ['links', 'rechts'],
  ['linke', 'rechte'],
  ['linker', 'rechter'],
  ['linkes', 'rechtes'],
] as const;

/** `text` with left and right changed over, such as "Side pod right" for "Side pod left", or `null` where it says no side. */
export function otherSide(text: string): string | null {
  let found = false;
  const said = text.replace(/[\p{L}\p{N}]+/gu, (word) => {
    const lower = word.toLowerCase();
    const pair = SIDES.find(([left, right]) => lower === left || lower === right);
    if (!pair) return word;
    found = true;
    const other = lower === pair[0] ? pair[1] : pair[0];
    if (word === lower) return other;
    return word === word.toUpperCase() ? other.toUpperCase() : other.charAt(0).toUpperCase() + other.slice(1);
  });
  return found ? said : null;
}

/** A text of the original: the feature, and what it says there. */
export interface PartText {
  id: string;
  name: string;
  says: string;
}

/** The texts of a part that are switched on. */
export function textsOf({ features }: Pick<PartView, 'features'>): PartText[] {
  return features.flatMap(({ id, name, kind, suppressed, inputs }) =>
    kind === 'text' && !suppressed && typeof inputs.text === 'string' ? [{ id, name, says: inputs.text }] : [],
  );
}

/** Whether the app can make a mirror image of `part`: one the user makes, with something to mirror, that follows no other one itself and is no piece of one. */
export const canMirror = (part: PartView): boolean => part.follows === undefined && part.piece === undefined && part.features.length > 0 && isMade(part);

/** The parts that follow `part`. */
export const imagesOf = (parts: readonly PartView[], part: string): PartView[] => parts.filter(({ follows }) => follows === part);

export interface MirrorValues {
  /** What the new part is called. One that is there already keeps its name. */
  name: string;
  /** The plane between the two, or empty while the image stands nowhere and nobody named one. */
  across: string;
  /** What each text of the original says on the image, by its id. */
  texts: Record<string, string>;
  intent: string;
}

/** What the form is about: the original, and the part that follows it already. */
export interface Pair {
  of: PartView;
  image: PartView | null;
}

type Model = { parts: PartView[]; places: readonly PlaceView[]; skeleton: readonly ElementView[] };

/** The plane the image stands across, by its first mirrored place. */
const acrossOf = (places: readonly PlaceView[], image: string): string => places.find(({ part, mirrors }) => part === image && mirrors)?.mirrors?.across ?? '';

/** The planes the form offers: those of the skeleton, and the three through the project's origin. */
export function planesOf({ skeleton }: Pick<Model, 'skeleton'>): string[] {
  return [...skeleton.filter(({ kind }) => kind === 'plane').map(({ name }) => name), ...BASE_PLANES];
}

/** What the form starts with, and what a field has that the user has not touched. `called` names an image whose original says no side. */
export function startMirror(typed: Partial<MirrorValues>, { of, image }: Pair, { parts, places }: Model, called: (name: string) => string, intent: string): MirrorValues {
  const mirrored = image && textsOf(image);
  const says = (text: PartText) => mirrored?.find(({ id }) => id === text.id)?.says ?? otherSide(text.says) ?? text.says;
  return {
    name: image?.name ?? freeName(otherSide(of.name) ?? called(of.name), (name) => nameTaken(parts, null, name) !== null),
    across: image ? acrossOf(places, image.id) : 'XZ',
    intent: image ? '' : intent,
    ...typed,
    texts: { ...Object.fromEntries(textsOf(of).map((text) => [text.id, says(text)])), ...typed.texts },
  };
}

/** The call the form makes, or `null` while something it needs is missing, or while it would change nothing. */
export function mirrorCall(values: MirrorValues, pair: Pair, model: Model): EditCall | null {
  const { of, image } = pair;
  const [name, across, intent] = [tidied(values.name), values.across, values.intent.trim()];
  const texts = textsOf(of).map(({ id }) => ({ id, text: (values.texts[id] ?? '').trim() }));
  if (texts.some(({ text }) => text === '')) return null;
  const said = { ...(texts.length > 0 && { texts }) };
  if (image) {
    const was = startMirror({}, pair, model, String, '');
    const moves = across !== was.across;
    const reads = textsOf(image);
    const rewords = texts.some(({ id, text }) => reads.find((one) => one.id === id)?.says !== text);
    if (!moves && !rewords) return null;
    return { tool: 'mirror_part', input: { part: image.id, of: of.id, ...(moves && { across }), ...said } };
  }
  const made = newPart(name, model.parts);
  if (made.part === '' || across === '' || nameTaken(model.parts, null, name)) return null;
  return { tool: 'mirror_part', input: { part: made.part, of: of.id, across, name, ...said, ...(intent !== '' && { intent }) } };
}

/** What `selected`, which is on an image, is on `original`: the faces have the same names there. The whole part where it is not in sight. */
export function onOriginal({ reference }: Selected, original: string, meshes: readonly PartMesh[]): SelectTarget {
  const whole: SelectTarget = { part: { part: original } };
  if (reference === null) return whole;
  if ('feature' in reference) return { features: [{ part: original, feature: reference.feature }] };
  for (const { handle, faces, edges } of meshes.find(({ part }) => part === original)?.bodies ?? []) {
    const is = (face: number, name: string) => faces[face]?.includes(name) ?? false;
    if ('face' in reference) {
      const face = faces.findIndex((names) => names.includes(reference.face));
      if (face >= 0) return { face: { handle, face, part: original } };
      continue;
    }
    const [a, b] = reference.edge;
    const edge = edges.find(([f, g]) => (is(f, a) && is(g, b)) || (is(f, b) && is(g, a)));
    if (edge) return { edge: { handle, faces: edge, part: original } };
  }
  return whole;
}
