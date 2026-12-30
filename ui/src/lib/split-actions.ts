// The actions of parts that print in pieces (F-803), one of each for every
// part they are for, so the palette, the project tree, the Checks tab and
// Print prep share them (NF-20): split a part that is too big for its
// printer, move its cuts, print it whole again, look at it in pieces, and the
// way from a piece to the part it belongs to.
import type { Actions } from './actions';
import type { PartView } from './core';
import type { CoreState } from './core-state.svelte';
import { t, type MessageKey } from './i18n/index.svelte';
import { lockedBy, openCuts } from './menu/design-bar';
import type { EditMenu } from './menu/edit-menu.svelte';
import { partName } from './names.svelte';
import { inPieces, isTooBig, wholeOf, whyNotSplit } from './pieces';
import { partShown } from './print-prep';
import type { View } from './view.svelte';

/**
 * Splits the part `id`, or the one it is a piece of, with the cuts the core
 * finds, and shows its pieces. Says whether it did.
 */
export async function split(core: CoreState, view: View, id: string, label: MessageKey = 'edit.split'): Promise<boolean> {
  const part = wholeOf(core.parts, id);
  view.splitting = part;
  try {
    const result = await core.edit('split_part', { part }, t(label, { part: partName(part) }));
    if (result?.ok) view.inPieces.add(part);
    return result?.ok ?? false;
  } finally {
    view.splitting = null;
  }
}

/** Why no part can be split or put together now, whatever its size. */
function busy(core: CoreState, view: View): MessageKey | null {
  if (view.splitting !== null) return 'split.running';
  if (core.recovery !== null || !core.tools.some(({ name }) => name === 'split_part')) return 'split.whyNoTool';
  return lockedBy(core);
}

/** Whether something in the window is under the user's hands, which a split of the app's own would pull away. */
const inHand = (view: View, menu: EditMenu): boolean => menu.bar !== null || view.dialog !== null;

/** Whether the view shows what a split does: the pieces in the part's place, in Design and in Print prep's list. */
const showsPieces = (view: View): boolean => view.mode === 'design' || view.mode === 'print';

/** The part in the state it has now. */
const thisTry = (core: CoreState, part: string): string => `${core.project?.folder} ${part}@${core.project?.revision ?? 0}`;

/**
 * Splits the part that the core says to split without a question, in the
 * automatic mode (F-804), as soon as the user's hands are free and the view
 * shows what it does: one undo step like that of a click. A refusal leaves the
 * question to the user, since the core asks from then on.
 */
export function splitByItself(core: CoreState, view: View, menu: EditMenu): void {
  const { offer } = core.splitting;
  if (!offer?.by_itself || !showsPieces(view) || busy(core, view) !== null || inHand(view, menu) || view.splitTried === thisTry(core, offer.part)) return;
  const { part } = offer;
  view.splitTried = thisTry(core, part);
  void split(core, view, part, 'edit.splitItself').then((done) => {
    if (done) view.splitItself = { part, as: thisTry(core, part) };
  });
}

/**
 * The card on a part that is too big for its printer (F-804): the question
 * whether to split it, or the note that the app did, until the project
 * changes again. It stands in Design, where the part is shaped: Print prep has
 * a button and a list for it, and elsewhere the whole part stands. `null` while
 * there is neither, or a form has the view.
 */
export function splitCard(core: CoreState, view: View, menu: EditMenu): { part: string; done: boolean } | null {
  if (view.mode !== 'design' || inHand(view, menu)) return null;
  const note = view.splitItself;
  if (note && note.as === thisTry(core, note.part)) return { part: note.part, done: true };
  const { offer } = core.splitting;
  const asks = offer !== null && (!offer.by_itself || view.splitTried === thisTry(core, offer.part));
  return asks ? { part: offer.part, done: false } : null;
}

/** Registers what answers that card, for its buttons (F-804). */
export function registerSplitCard(actions: Actions, core: CoreState, view: View): void {
  actions.register({
    id: 'splitCard.no',
    label: () => 'split.notNow',
    title: () => 'split.notNowTitle',
    palette: false,
    enabled: () => core.splitting.offer !== null && view.splitting === null,
    run: () => void core.dismissSplitOffer(),
  });
  actions.register({
    id: 'splitCard.undo',
    label: () => 'action.undo',
    palette: false,
    enabled: () => view.splitting === null,
    run: () => void core.undo(),
  });
  actions.register({
    id: 'splitCard.ok',
    label: () => 'split.ok',
    palette: false,
    run: () => (view.splitItself = null),
  });
}

/** Registers Print prep's button, which splits the part on the plate. */
export function registerSplitButton(actions: Actions, core: CoreState, view: View): void {
  const part = () => partShown(core, view);
  const why = (): MessageKey | null => {
    const shown = part();
    if (!shown) return core.parts.length > 0 ? 'prep.whyPickPart' : 'prep.whyNoPart';
    return whyNotSplit(core, shown.id) ?? busy(core, view);
  };
  actions.register({
    id: 'prep.split',
    label: () => 'prep.split',
    title: () => (part() ? 'split.title' : 'prep.split'),
    params: () => ({ part: partName(wholeOf(core.parts, part()?.id ?? '')) }),
    enabled: () => why() === null,
    why,
    run: () => void split(core, view, part()!.id),
  });
}

/** Registers what acts on each split part, on each piece and on each part that is too big, and returns what takes it out again. */
export function registerSplitActions(actions: Actions, core: CoreState, view: View, menu: EditMenu): () => void {
  const free = () => busy(core, view) === null;
  const why = () => busy(core, view);
  const params = (part: string) => () => ({ part: partName(part) });
  const show = (part: string) => {
    view.showTree('parts');
    void core.selectTarget({ part: { part } }, false);
  };
  const run = (id: string, again: boolean) =>
    actions.register({
      id: `split.run.${id}`,
      label: () => (view.splitting === id ? 'split.running' : again ? 'split.again' : 'split.run'),
      title: () => (again ? 'split.againTitle' : 'split.title'),
      params: params(id),
      enabled: free,
      why,
      run: () => void split(core, view, id),
    });
  const cuts = (id: string, again: boolean) =>
    actions.register({
      id: `split.cuts.${id}`,
      label: () => (again ? 'split.cuts' : 'split.choose'),
      title: () => (again ? 'split.cutsTitle' : 'split.chooseTitle'),
      params: params(id),
      enabled: () => free() && !menu.sending,
      why,
      run: () => openCuts({ actions, view, menu }, id),
    });
  const whole = ({ id }: PartView) => [
    run(id, true),
    cuts(id, true),
    actions.register({
      id: `split.whole.${id}`,
      label: () => 'split.whole',
      title: () => 'split.wholeTitle',
      params: params(id),
      enabled: free,
      why,
      run: () => void core.edit('split_part', { part: id, cuts: [] }, t('edit.unsplit', { part: partName(id) })),
    }),
    actions.register({
      id: `split.show.${id}`,
      label: () => 'split.show',
      title: () => 'split.showTitle',
      params: params(id),
      pressed: () => view.mode === 'design' && view.inPieces.has(id),
      run: () => {
        // The other modes show the whole part, or one piece on the plate.
        const shown = view.mode === 'design' && view.inPieces.has(id);
        view.mode = 'design';
        // A piece that is selected would show no more, so its whole part is.
        if (shown && core.partInView && core.partInView.id !== id && wholeOf(core.parts, core.partInView.id) === id) show(id);
        if (shown) view.inPieces.delete(id);
        else view.inPieces.add(id);
      },
    }),
  ];
  const piece = ({ id, piece }: PartView) => [
    actions.register({
      id: `split.of.${id}`,
      label: () => (piece!.number === undefined ? 'split.joins' : 'split.of'),
      title: () => 'split.ofTitle',
      params: () => ({ part: partName(piece!.of), number: String(piece!.number ?? '') }),
      palette: false,
      run: () => show(piece!.of),
    }),
  ];
  const tooBig = new Set(core.checks.filter(({ results }) => results.some(isTooBig)).map(({ part }) => part));
  const removes = core.parts.flatMap((part) => {
    if (part.piece) return piece(part);
    if (inPieces(part)) return whole(part);
    return tooBig.has(part.id) ? [run(part.id, false), cuts(part.id, false)] : [];
  });
  return () => removes.forEach((remove) => remove());
}

/** What the right-click menu offers for a part that is selected as a whole, by the ids of the actions (F-120). */
export function splitEntries(actions: Actions, core: CoreState): string[] {
  const [only, more] = core.selectedRefs;
  if (only?.kind !== 'part' || more) return [];
  return ['run', 'cuts', 'whole', 'show'].map((id) => `split.${id}.${only.part}`).filter((id) => actions.has(id));
}
