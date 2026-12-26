// What the section view goes through, in words and colours (F-109): a part
// by its name in the colour of its number in the project, and a bought part
// by its size in the colour of its kind. The parts keep their colours while
// the plane moves, so a colour means one thing.
import type { Bought, PartMesh, PartView, SelectTarget } from './core';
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

/** The feature that made the bought body `handle` of `part`. */
function featureOf({ part, handle }: Stand, meshes: PartMesh[]): string | null {
  return meshes.find((mesh) => mesh.part === part)?.bodies.find((body) => body.standard_part && body.handle === handle)?.body ?? null;
}

/** The thing the body `stand` shows a piece of. A `plain` part has no colour of its own, as on the overhang map, whose colours say how a face lies. */
export function cutThing(stand: Stand, parts: PartView[], meshes: PartMesh[], bought: Bought[], plain = false): CutThing {
  const { part } = stand;
  const feature = stand.standard ? featureOf(stand, meshes) : null;
  if (!stand.standard || feature === null) {
    const index = parts.findIndex(({ id }) => id === part);
    const paint = partPaint(Math.max(index, 0));
    return { id: `part.${part}`, name: partName(part), paint: plain ? { ...paint, color: 'plain' } : paint, target: { part: { part } } };
  }
  const target: SelectTarget = { features: [{ part, feature }] };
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
