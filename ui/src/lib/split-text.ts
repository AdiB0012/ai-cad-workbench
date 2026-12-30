// What a split did, in words (F-803, F-507): how many pieces the part prints
// in, what joins each two of them, and what there is to buy and print for it.
// Every number is the core's (AD-04).
import type { EditResult, SplitMeasure, ToolWarning } from './core/types';
import { t } from './i18n/index.svelte';
import { jointName } from './joints/choice';
import { partName } from './names.svelte';

/** What there is to buy for the joints, in one line, or in none. */
export function buyLines(buy: NonNullable<SplitMeasure['buy']>): string[] {
  const list = buy.map(({ what, size, count }) => t(`joint.buy.${what}`, { count: String(count), size })).join(', ');
  return list === '' ? [] : [t('joint.buy', { list })];
}

/** The lines of what `split_part` measured. Where the pins and keys are `listed` below, no line names them. */
export function splitLines({ pieces, joints, buy = [], print = [] }: SplitMeasure, listed = false): string[] {
  if (pieces.length === 0) return [t('split.doneWhole')];
  const joined = joints.map(({ between: [a, b], kind, count }) => {
    const name = jointName(kind);
    return t('split.joint', { a: partName(a), b: partName(b), joint: count > 1 ? t('split.jointCount', { joint: name, count }) : name });
  });
  return [
    t('split.done', { count: pieces.length }),
    ...joined,
    ...buyLines(buy),
    ...(listed ? [] : print).map(({ part, count }) => t('joint.print', { part: partName(part), count: String(count) })),
  ];
}

/** The answer with the note on default fits once: each joint of a split gives its own, and all say to print the same coupon. */
export function fitsOnce(result: EditResult): EditResult {
  const isFit = ({ code }: ToolWarning) => code === 'FIT_UNCALIBRATED';
  const first = result.warnings.find(isFit);
  return { ...result, warnings: result.warnings.filter((warning) => !isFit(warning) || warning === first) };
}
