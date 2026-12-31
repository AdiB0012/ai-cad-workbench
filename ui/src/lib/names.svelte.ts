// What the window calls parts and features (D-03, F-107): by their names. An
// id is what tools, references and files use, so it stays in what the window
// sends and the names are only in what it shows. The core says each name with
// the model; an id it does not know, such as one of a part that was deleted
// since, reads the way the core makes a name of it.
import type { PartView, PreviewView } from './core';

/** The most characters a name has, as the tools take it. */
export const NAME_MAX = 60;

interface Known {
  name: string;
  /** It is a component that stands in the project by itself. */
  alone: boolean;
  features: Map<string, string>;
}

let known = $state.raw<ReadonlyMap<string, Known>>(new Map());

/** Takes the names from the model, and those of a waiting preview's new parts and features. */
export function learnNames(parts: PartView[], preview: PreviewView | null): void {
  const names = new Map<string, Known>();
  for (const part of preview?.parts ?? []) {
    names.set(part.part, { name: part.name, alone: false, features: new Map(part.features.map((f) => [f.id, f.name])) });
  }
  for (const part of parts) {
    const drafted = names.get(part.id)?.features ?? [];
    names.set(part.id, { name: part.name, alone: part.bought, features: new Map([...drafted, ...part.features.map((f) => [f.id, f.name] as const)]) });
  }
  known = names;
}

/** The name an id reads as: `motor_mount` is "Motor mount". */
export function readable(id: string): string {
  const text = id.split('_').filter(Boolean).join(' ');
  return text === '' ? id : text.charAt(0).toUpperCase() + text.slice(1);
}

/** What the part `id` is called. */
export function partName(id: string): string {
  return known.get(id)?.name ?? readable(id);
}

/** Whether the part `id` is a component that stands in the project by itself, so the two are one thing. */
export function isAlone(id: string): boolean {
  return known.get(id)?.alone ?? false;
}

/** What several parts are called, in their order. */
export function partNames(ids: readonly string[]): string[] {
  return ids.map(partName);
}

/** What a feature of `part` is called. */
export function featureName(part: string, id: string): string {
  return known.get(part)?.features.get(id) ?? readable(id);
}

/** What the model calls `id`, a feature of `part` or a part; `null` for anything else, such as a parameter. */
export function nameOf(part: string, id: string): string | null {
  return known.get(part)?.features.get(id) ?? known.get(id)?.name ?? null;
}

/** A feature with its part, as in "Motor mount · Holes". */
export function fullName(part: string, feature: string): string {
  return `${partName(part)} · ${featureName(part, feature)}`;
}

/** What uses something, from the `part/feature` the core names it by. */
export function pathName(path: string): string {
  const [part = '', feature] = path.split('/', 2);
  return feature === undefined ? path : fullName(part, feature);
}

/** Whether `face` is the one a cut left on a piece of a split part, whose name nobody gave (F-803). */
export const isCutFace = (face: string): boolean => /^cut_piece\[[^\]]*\]\.face$/.test(face);

/** What a place of `part` is called: the first one has the part's own id, and the others were given a name. */
export function placeName(place: string, part: string): string {
  return place === part ? partName(part) : place;
}

/** A name as it is kept: one line, with single spaces between its words. */
export function tidied(text: string): string {
  return text.trim().split(/\s+/).join(' ');
}

/** The other part that is called `name` already. Capitals do not tell two names apart. */
export function nameTaken(parts: PartView[], id: string | null, name: string): PartView | null {
  const wanted = tidied(name).toLowerCase();
  return parts.find((part) => part.id !== id && part.name.toLowerCase() === wanted) ?? null;
}

/** The first name for a new part that no other part has: `Wheel`, then `Wheel 2`. */
export function freePartName(wanted: string, parts: PartView[]): string {
  let name = wanted;
  for (let n = 2; nameTaken(parts, null, name) !== null; n += 1) name = `${wanted} ${n}`;
  return name;
}
