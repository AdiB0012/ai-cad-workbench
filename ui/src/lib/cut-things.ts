// What the section view goes through, in words and colours (F-109): a part
// by its name in the colour of its number in the project, or in that of a
// component when the user buys it, and a bought part by its size in the
// colour of its kind. A file the user brought in goes by
// its own name, in the colour of a component (F-700). The parts keep their colours while
// the plane moves, so a colour means one thing.
import type { BodyMesh, Bought, PartMesh, PartView, ReferenceFile, SelectTarget } from './core';
import { boughtKey, boughtName } from './gist';
import { t } from './i18n/index.svelte';
import { partName } from './names.svelte';
import { boughtPaint, type CutPaint, partPaint } from './viewport/cut';
import type { Stand } from './viewport/stands';

/** One thing the plane may go through. */
export interface CutThing {
  /** Tells it from the others. The same screw at two places is one thing. */
  id: string;
  name: string;
  paint: CutPaint;
  /** What a click on its cut selects: the part, or the feature that places a bought part. */
  target: SelectTarget;
}

/** The bought or imported body `stand` shows. Its name is the feature that made it. */
function bodyOf({ part, handle }: Stand, meshes: PartMesh[]): BodyMesh | null {
  return meshes.find((mesh) => mesh.part === part)?.bodies.find((body) => body.standard_part && body.handle === handle) ?? null;
}

/** The thing the body `stand` shows a piece of. A `plain` part has no colour of its own, as on the overhang map, whose colours say how a face lies. */
export function cutThing(stand: Stand, parts: PartView[], meshes: PartMesh[], bought: Bought[], files: ReferenceFile[], plain = false): CutThing {
  const { part } = stand;
  const body = stand.standard ? bodyOf(stand, meshes) : null;
  if (body === null) {
    const index = parts.findIndex(({ id }) => id === part);
    const paint = parts[index]?.not_printed ? boughtPaint('part') : partPaint(Math.max(index, 0));
    return { id: `part.${part}`, name: partName(part), paint: plain ? { ...paint, color: 'plain' } : paint, target: { part: { part } } };
  }
  const feature = body.body;
  const target: SelectTarget = { features: [{ part, feature }] };
  const imported = parts.find(({ id }) => id === part)?.features.find(({ id, kind }) => id === feature && kind === 'import');
  if (imported) {
    const file = files.find((known) => known.file === imported.inputs.file);
    const paint = { ...boughtPaint('component'), ...(body.open && { open: body.open }) };
    return { id: `import.${file?.file ?? `${part}.${feature}`}`, name: file?.name ?? imported.name, paint, target };
  }
  const item = bought.find(({ at }) => at.some((where) => where.part === part && where.feature === feature))?.item;
  if (!item) return { id: `bought.${part}.${feature}`, name: t('viewport.keyBought'), paint: boughtPaint('component'), target };
  return { id: `bought.${boughtKey(item)}`, name: boughtName(item), paint: boughtPaint(item.kind), target };
}

/** The things of `stands`, each once, in the order they come. */
export function thingsOf(stands: Stand[], thing: (stand: Stand) => CutThing): CutThing[] {
  const things = new Map<string, CutThing>();
  for (const stand of stands) {
    const one = thing(stand);
    if (!things.has(one.id)) things.set(one.id, one);
  }
  return [...things.values()];
}
