// A test piece (F-513): a small block round one hole or joint of a part, to
// print before the whole part. The core cuts it and knows what it can be cut
// round; here is only which features the window offers it for, and how the
// user tries the print by hand.
import type { Actions } from './actions';
import type { FeatureView, PartView, SideId } from './core';
import type { CoreState } from './core-state.svelte';
import type { MessageKey } from './i18n/index.svelte';
import { featureName, partName } from './names.svelte';
import type { View } from './view.svelte';

/** Stands for the test piece among what was exported, beside the ids of the parts. No part has it: an id holds no hyphen. */
export const TEST_PIECE = 'test-piece';

/** The types of features that take something: a hole of any kind, and either side of a joint. */
const FITTED = ['hole', 'pin', 'alignment_pin', 'dovetail', 'snap_fit', 'split_joint'];

/** Whether the window offers a test piece of `feature`. The core has the last word: it says why there is none of it. */
export function canTry({ kind, suppressed, inputs }: FeatureView): boolean {
  return !suppressed && (FITTED.includes(kind) || (kind === 'gear' && inputs.bore !== undefined));
}

/** The holes and joints of `part` the user can print a test piece of, in the order the part is built. */
export function tryable(part: PartView | null | undefined): FeatureView[] {
  return part?.features.filter(canTry) ?? [];
}

/** How the user tries a printed hole or joint by hand, by the kind the core names. */
const TRIED: Record<string, MessageKey> = {
  clearance: 'testPiece.try.clearance',
  tapped: 'testPiece.try.tapped',
  heat_insert: 'testPiece.try.heat_insert',
  captive_nut: 'testPiece.try.captive_nut',
  bearing_seat: 'testPiece.try.bearing_seat',
  gear: 'testPiece.try.gear',
  pin: 'testPiece.try.pin',
  alignment_pin: 'testPiece.try.pin',
  dovetail: 'testPiece.try.dovetail',
  snap_fit: 'testPiece.try.snap_fit',
  split_joint: 'testPiece.try.split_joint',
};

export function howToTry(kind: string): MessageKey {
  return TRIED[kind] ?? 'testPiece.try.plain';
}

/** A hole or a joint as a choice's value, and back. */
export const sideKey = ({ part, feature }: SideId): string => `${part}/${feature}`;

/** Registers what opens the form: for the hole or joint that is picked, and for each part with one. Returns what takes them out again. */
export function registerTestPieceActions(actions: Actions, core: CoreState, view: View): () => void {
  const picked = () => (core.selection && canTry(core.selection.feature) ? core.selection : null);
  const removes = [
    actions.register({
      id: 'testPiece.picked',
      label: () => 'testPiece.print',
      title: () => (picked() ? 'testPiece.printTitle' : 'testPiece.print'),
      params: () => ({ part: partName(picked()?.part ?? ''), feature: featureName(picked()?.part ?? '', picked()?.feature.id ?? '') }),
      enabled: () => picked() !== null,
      why: () => (picked() ? null : 'testPiece.whyPick'),
      run: () => {
        const selection = picked();
        if (selection) view.openTestPiece(selection.part, selection.feature.id);
      },
    }),
    ...core.parts.map(({ id }) =>
      actions.register({
        id: `testPiece.of.${id}`,
        label: () => 'testPiece.print',
        title: () => 'testPiece.printOf',
        params: () => ({ part: partName(id) }),
        enabled: () => tryable(core.parts.find((part) => part.id === id)).length > 0,
        why: () => 'testPiece.whyNone',
        run: () => view.openTestPiece(id),
      }),
    ),
  ];
  return () => removes.forEach((remove) => remove());
}
