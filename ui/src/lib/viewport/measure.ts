// Measuring in the viewport (F-109). The numbers come from the core's
// `measure@1`, which the geometry worker runs on the kernel's shapes, never
// from the mesh: the window only picks faces and names them.
import type { EditResult } from '../core';
import type { MessageKey } from '../i18n/index.svelte';

/** A face reference as `measure@1` takes it (Appendix B, 5). */
export interface FaceRef {
  face: string;
  expect?: 'all';
}

/** One picked face: its part and the reference that names it, or `null` when none can. */
export interface Picked {
  part: string;
  ref: FaceRef | null;
}

/** One line of the result: a message and its values, or why it failed. */
export interface Line {
  key: MessageKey;
  params: Record<string, string>;
}

/**
 * The reference for face `face` of a body whose faces carry `names`: a
 * name only that face carries, or else its first name with `expect: all`,
 * which measures every face of that name together. `null` for a face
 * with no name.
 */
export function refFor(names: string[][], face: number): FaceRef | null {
  const own = names[face] ?? [];
  const counts = new Map<string, number>();
  for (const list of names) {
    for (const name of new Set(list)) {
      counts.set(name, (counts.get(name) ?? 0) + 1);
    }
  }
  const unique = own.find((name) => counts.get(name) === 1);
  if (unique) {
    return { face: unique };
  }
  const first = own[0];
  return first ? { face: first, expect: 'all' } : null;
}

/** A value as the window shows it: to 0.01 (NF-21). */
function shown(value: unknown): string {
  return typeof value === 'number' ? value.toFixed(2) : String(value);
}

/**
 * What to show for the faces picked: one face's area and, if it is round,
 * its radius; two faces' distance and, if they are flat, their angle.
 * `read` runs `measure@1` on the core. A measurement the face cannot give,
 * such as the radius of a flat face, is left out; any other refusal says
 * why.
 */
export async function measure(
  picks: Picked[],
  read: (input: unknown) => Promise<EditResult | null>,
): Promise<Line[]> {
  if (picks.length === 0) {
    return [];
  }
  if (picks.some((p) => p.ref === null)) {
    return [{ key: 'viewport.measureNoName', params: {} }];
  }
  const [first, second] = picks;
  if (!first) {
    return [];
  }
  if (second && second.part !== first.part) {
    return [{ key: 'viewport.measureOnePart', params: {} }];
  }
  const refs = picks.map((p) => p.ref);
  const asks: [string, string, MessageKey, boolean][] = second
    ? [
        ['distance', 'distance_mm', 'viewport.measureDistance', false],
        ['angle', 'angle_deg', 'viewport.measureAngle', true],
      ]
    : [
        ['area', 'area_mm2', 'viewport.measureArea', false],
        ['radius', 'radius_mm', 'viewport.measureRadius', true],
      ];
  const answers = await Promise.all(asks.map(([what]) => read({ part: first.part, what, refs })));
  const lines: Line[] = [];
  answers.forEach((answer, i) => {
    const [, field, key, optional] = asks[i]!;
    if (answer?.ok && answer.measure[field] !== undefined) {
      lines.push({ key, params: { value: shown(answer.measure[field]) } });
    } else if (!answer) {
      lines.push({ key: 'viewport.measureNoAnswer', params: {} });
    } else if (!(optional && answer.error?.code === 'INVALID_INPUT')) {
      lines.push({ key: 'viewport.measureFailed', params: { reason: answer.error?.message ?? '' } });
    }
  });
  return lines;
}
