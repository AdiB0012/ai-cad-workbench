// What a split did, in words (F-803, F-507): how many pieces the part prints
// in, what joins each two of them, and what there is to buy and print for it.
// Every number is the core's (AD-04).
import type { JointKind } from './core/types';
import { t } from './i18n/index.svelte';
import { jointName } from './joints/choice';
import { partName } from './names.svelte';

/** What `split_part` measured (Appendix A, 2.52). */
export interface SplitMeasure {
  part: string;
  pieces: { part: string; number: number; fits: boolean }[];
  joints: { between: [string, string]; kind: JointKind; count: number }[];
  buy?: { what: 'screw' | 'heat_insert'; size: string; count: number }[];
  print?: { part: string; count: number }[];
}

/** Its lines. Where the pins and keys are `listed` below, no line names them. */
export function splitLines({ pieces, joints, buy = [], print = [] }: SplitMeasure, listed = false): string[] {
  if (pieces.length === 0) return [t('split.doneWhole')];
  const joined = joints.map(({ between: [a, b], kind, count }) => {
    const name = jointName(kind);
    return t('split.joint', { a: partName(a), b: partName(b), joint: count > 1 ? t('split.jointCount', { joint: name, count }) : name });
  });
  const list = buy.map(({ what, size, count }) => t(`joint.buy.${what}`, { count: String(count), size })).join(', ');
  return [
    t('split.done', { count: pieces.length }),
    ...joined,
    ...(list === '' ? [] : [t('joint.buy', { list })]),
    ...(listed ? [] : print).map(({ part, count }) => t('joint.print', { part: partName(part), count: String(count) })),
  ];
}
