// What Balance draws over the car (F-406; docs/architecture.md, "The
// vehicle's balance"): where it all balances, what each axle carries, and the
// way each cable takes. The core says where each of them is.
import { tenths } from '../balance';
import type { BalanceView } from '../core';
import { t } from '../i18n/index.svelte';
import { NO_MARKS, type Marks } from './marks';

/** What the view draws of a balance: the centre of mass, what each axle carries and the way of each cable. `lowest` is how low the model reaches. */
export function balanceMarks({ all, axles, cables }: BalanceView, lowest: number | null): Marks {
  const split = axles.state === 'two' ? axles.split : null;
  const ground = axles.state === 'two' ? axles.front_at_mm[2] : null;
  const front = split && Math.round(split.front_pct * 10) / 10;
  return {
    ...NO_MARKS,
    centre: all && { at: all.centre_mm, bottom: ground ?? lowest ?? all.centre_mm[2], label: t('analyze.centre') },
    tags:
      axles.state === 'two' && split && front !== null
        ? [
            { at: axles.front_at_mm, label: t('balance.tagFront', { mass: Math.round(split.front_g), share: tenths(front) }) },
            { at: axles.rear_at_mm, label: t('balance.tagRear', { mass: Math.round(split.rear_g), share: tenths(100 - front) }) },
          ]
        : [],
    ways: cables.flatMap(({ run }) => (run ? [run.corners] : [])),
  };
}
