// The actions of the build plates in Print prep (F-511): arranging the
// parts that are ready, what a plate can do, and what the user does with the
// piece they picked. Each is a registered action (NF-20). The tools behind
// them are `never_ai`, so nothing here is in the right-click menu (AC-23),
// and nothing prints by itself (F-810).
import type { Actions } from './actions';
import type { BuildPlateView, EditCall, EditResult, PieceId, PieceView } from './core';
import type { CoreState } from './core-state.svelte';
import { t, type MessageKey } from './i18n/index.svelte';
import { partName } from './names.svelte';
import { freePlate, holds, leftOver, openPieces, pickedPiece, pieceKey, piecesOf, pieceName, piecesKey, plateKey, plateNumbered } from './plates';
import { partOnPlate, plateShown } from './print-prep';
import { openInSlicerText, pickSlicer } from './project-actions';
import { isReference } from './references';
import type { View } from './view.svelte';

const waits = (core: CoreState): MessageKey | null => (core.pendingChange === null ? null : 'design.waiting');

/** Sends `calls` as one hand edit, so it is one undo step (F-107). What the core refuses, or found no plate for, shows on the plate's bar. */
async function change(core: CoreState, view: View, calls: EditCall[], label: string): Promise<EditResult | null> {
  view.plateAnswer = null;
  const [only, ...others] = calls;
  if (!only) return null;
  const result = others.length === 0 ? await core.edit(only.tool, only.input, label) : await core.editAll(calls, label);
  if (result && (result.error !== null || leftOver(result.measure) !== null)) {
    view.plateAnswer = { result, revision: core.project?.revision ?? 0 };
  }
  return result;
}

/** Shows plate `number`, or another one with `piece` picked on it. A part in view that is not there leaves the view: the plate would give way to it. */
export function showPlate(core: CoreState, view: View, number: number): void {
  view.mode = 'print';
  view.planOpen = false;
  // The fit report stands over one part alone.
  view.sideTab = 'assistant';
  view.plate = number;
  view.piece = null;
  const plate = plateNumbered(core, number);
  const inView = core.partInView;
  if (plate && inView && !holds(plate, inView.id)) void core.clearSelection();
}

/** Puts `piece` where the user dragged it or typed it to be: at the nearest free place there. */
export function movePiece(core: CoreState, view: View, plate: number, piece: PieceId, at_mm: [number, number]): Promise<EditResult | null> {
  const place = { part: piece.part, copy: piece.copy, plate, at_mm };
  return change(core, view, [{ tool: 'change_plates', input: { place } }], t('plates.did.move', { piece: pieceName(piece, core), plate }));
}

/** Lays every part that is ready on plates of its own, beside the locked ones. */
async function arrange(core: CoreState, view: View): Promise<void> {
  const pieces = core.buildPlates.to_arrange.map(({ part, count }) => ({ part, count }));
  view.mode = 'print';
  view.sideTab = 'assistant';
  view.piece = null;
  const result = await change(core, view, [{ tool: 'arrange_plates', input: { pieces } }], t('plates.did.arrange'));
  if (!result?.ok) return;
  const { plates } = core.buildPlates;
  const inView = core.partInView?.id;
  const own = plates.find((plate) => inView !== undefined && holds(plate, inView));
  const first = own ?? plates.find((plate) => !plate.locked) ?? plates[0];
  if (first) showPlate(core, view, first.number);
}

/** Puts what is left to print of `part` on plates, or one more piece when nothing is. The plates stay as they are. */
async function put(core: CoreState, view: View, part: string): Promise<void> {
  const pieces = piecesOf(core, part);
  const count = Math.max(1, pieces ? openPieces(pieces) : 1);
  const input = { pieces: [{ part, count }], keep_plates: true };
  const result = await change(core, view, [{ tool: 'arrange_plates', input }], t('plates.did.put', { part: partName(part) }));
  if (result?.ok) view.plate = null;
}

/** Moves `piece` from its plate to the plate `to`, and shows it there. */
async function moveTo(core: CoreState, view: View, piece: PieceView, to: number, label: string): Promise<void> {
  const { part, copy } = piece;
  const result = await change(core, view, [{ tool: 'change_plates', input: { place: { part, copy, plate: to } } }], label);
  if (!result?.ok) return;
  view.plate = to;
  view.piece = { part, copy };
}

/** Opens the form that records the print of plate `number`, below its name in the list. */
function startRecording(core: CoreState, view: View, number: number): void {
  const plate = plateNumbered(core, number);
  if (!plate) return;
  showPlate(core, view, number);
  view.expand('project');
  view.platePrint = { plate: number, pieces: piecesKey(plate), folder: core.project?.folder ?? '', failed: [], note: '', sending: false, answer: null, opened: true };
}

/** Sends the open form as one hand edit: a record for each part on the plate, and one undo step (F-903). */
async function record(core: CoreState, view: View): Promise<void> {
  const form = view.platePrint;
  if (!form || form.sending) return;
  const note = form.note.trim();
  form.sending = true;
  const failed = form.failed.map(({ part, copy }) => ({ part, copy }));
  const input = { plate: form.plate, ...(failed.length > 0 ? { failed } : {}), ...(note ? { note } : {}) };
  const result = await core.edit('record_plate', input, t('plates.did.record', { plate: form.plate }));
  form.sending = false;
  // The answer is for the form that sent it, not one opened since.
  if (view.platePrint !== form) return;
  if (result?.ok) view.platePrint = null;
  else form.answer = result;
}

/** Why the button above the view that arranges the parts cannot do so, or `null` when it can. */
export function whyNotArrange(core: CoreState): MessageKey | null {
  if (core.parts.length === 0) return 'prep.whyNoPart';
  if (core.buildPlates.to_arrange.length > 0) return waits(core);
  return core.buildPlates.parts.length === 0 ? 'plates.whyNoTarget' : 'plates.whyNothing';
}

/** Registers what arranges the parts, what acts on the picked piece, and the buttons of the form that records a plate. */
export function registerPlateActions(actions: Actions, core: CoreState, view: View): void {
  actions.register({
    id: 'prep.plate',
    label: () => 'prep.plate',
    title: () => 'plates.arrangeTitle',
    enabled: () => whyNotArrange(core) === null,
    why: () => whyNotArrange(core),
    run: () => void arrange(core, view),
  });
  // The part on the plate alone: its bar offers to lay it beside others.
  const alone = () => (plateShown(core, view) === null ? partOnPlate(core, view) : null);
  const cannotPut = (): MessageKey | null => {
    const part = alone();
    if (view.mode !== 'print' || part === null) return 'plates.whyPickPart';
    if (isReference(part)) return 'reference.partTitle';
    if (piecesOf(core, part.id) === null) return 'plates.whyNoTarget';
    return waits(core);
  };
  actions.register({
    id: 'prep.put',
    label: () => 'plates.put',
    title: () => 'plates.putTitle',
    params: () => ({ part: partName(alone()?.id ?? '') }),
    enabled: () => cannotPut() === null,
    why: cannotPut,
    run: () => void put(core, view, alone()!.id),
  });

  const picked = (): { plate: BuildPlateView; piece: PieceView } | null => {
    const plate = plateShown(core, view);
    const piece = pickedPiece(core, view, plate);
    return plate && piece ? { plate, piece } : null;
  };
  const cannot = (): MessageKey | null => (picked() === null ? 'plates.whyPickPiece' : picked()!.plate.locked ? 'plates.whyLocked' : waits(core));
  const onPiece = (id: string, label: MessageKey, title: MessageKey, run: (at: { plate: BuildPlateView; piece: PieceView }) => void) =>
    actions.register({
      id,
      label: () => label,
      title: () => title,
      params: () => ({ piece: picked() ? pieceName(picked()!.piece, core) : '', part: partName(picked()?.piece.part ?? '') }),
      enabled: () => cannot() === null,
      why: cannot,
      run: () => run(picked()!),
    });
  const place = (input: Record<string, unknown>, label: string) => void change(core, view, [{ tool: 'change_plates', input }], label);
  onPiece('piece.turn', 'plates.turn', 'plates.turnTitle', ({ plate, piece }) => {
    const { part, copy, at_mm, turn_deg } = piece;
    place({ place: { part, copy, plate: plate.number, at_mm, turn_deg: (turn_deg + 90) % 360 } }, t('plates.did.turn', { piece: pieceName(piece, core) }));
  });
  onPiece('piece.more', 'plates.more', 'plates.moreTitle', ({ plate, piece }) =>
    place({ place: { part: piece.part, plate: plate.number } }, t('plates.did.more', { part: partName(piece.part) })),
  );
  onPiece('piece.off', 'plates.off', 'plates.offTitle', ({ piece }) =>
    place({ take_off: [{ part: piece.part, copy: piece.copy }] }, t('plates.did.off', { piece: pieceName(piece, core) })),
  );
  onPiece('piece.new', 'plates.toNew', 'plates.toNewTitle', ({ piece }) =>
    void moveTo(core, view, piece, freePlate(core), t('plates.did.toNew', { piece: pieceName(piece, core) })),
  );

  actions.register({
    id: 'plate.record.submit',
    label: () => 'prints.record',
    palette: false,
    enabled: () => view.platePrint !== null && !view.platePrint.sending,
    run: () => void record(core, view),
  });
  actions.register({
    id: 'plate.record.cancel',
    label: () => 'prints.cancel',
    palette: false,
    enabled: () => view.platePrint !== null,
    run: () => (view.platePrint = null),
  });
}

/** Registers what each plate can do and the rows of its list, and returns what takes them out again. */
export function registerPlateRows(actions: Actions, core: CoreState, view: View): () => void {
  const removes = core.buildPlates.plates.flatMap(({ number, pieces }) => {
    const now = () => plateNumbered(core, number);
    const params = () => ({ plate: String(number), slicer: core.slicer.in_use ?? '' });
    const key = plateKey(number);
    const send = (open: boolean) => {
      showPlate(core, view, number);
      view.expand('project');
      const label = open ? (core.slicer.in_use === null ? 'plates.did.open' : 'plates.did.openIn') : 'plates.did.export';
      void core.exportPlate(number, open, t(label, params()));
    };
    const cannotSend = (): MessageKey | null => {
      const printable = now()?.printable ?? null;
      if (printable !== true) return printable === null ? 'plates.whyRebuilds' : 'plates.whyBlocked';
      return waits(core);
    };
    return [
      actions.register({
        id: `plate.show.${number}`,
        label: () => 'plates.name',
        title: () => 'plates.showTitle',
        params,
        pressed: () => plateShown(core, view)?.number === number,
        run: () => showPlate(core, view, number),
      }),
      actions.register({
        id: `plate.lock.${number}`,
        label: () => (now()?.locked ? 'plates.unlock' : 'plates.lock'),
        title: () => (now()?.locked ? 'plates.unlockTitle' : 'plates.lockTitle'),
        params,
        pressed: () => now()?.locked ?? false,
        enabled: () => waits(core) === null,
        why: () => waits(core),
        run: () => {
          const locked = !now()?.locked;
          const label = t(locked ? 'plates.did.lock' : 'plates.did.unlock', params());
          void change(core, view, [{ tool: 'change_plates', input: { lock: { plate: number, locked } } }], label);
        },
      }),
      actions.register({
        id: `plate.export.${number}`,
        label: () => 'prep.export',
        title: () => 'plates.exportTitle',
        params,
        enabled: () => cannotSend() === null,
        why: cannotSend,
        run: () => send(false),
      }),
      actions.register({
        id: `plate.open.${number}`,
        label: () => (core.slicer.in_use === null ? 'plates.open' : 'plates.openIn'),
        params,
        // A second click while the first writes the file would open it twice.
        enabled: () => cannotSend() === null && core.exporting === null,
        why: cannotSend,
        run: () => send(true),
      }),
      actions.register({
        id: `slicer.pick.${key}`,
        label: () => 'slicer.pick',
        title: () => 'plates.pickFor',
        params,
        palette: false,
        enabled: () => core.exporting === null,
        run: () =>
          void pickSlicer(core).then((chosen) => {
            if (chosen) send(true);
          }),
      }),
      actions.register({
        id: `export.show.${key}`,
        label: () => 'export.show',
        title: () => 'plates.showFile',
        params,
        enabled: () => core.exportedFile(key) !== null,
        run: () => {
          const file = core.exportedFile(key);
          if (file !== null) void core.showExport(file);
        },
      }),
      actions.register({
        id: `plate.record.${number}`,
        label: () => 'plates.record',
        title: () => 'plates.recordTitle',
        params,
        enabled: () => waits(core) === null,
        why: () => waits(core),
        run: () => startRecording(core, view, number),
      }),
      actions.register({
        id: `piece.to.${number}`,
        label: () => 'plates.to',
        params: () => ({ ...params(), piece: movable()?.name ?? '' }),
        // The bar offers the plates a piece can go to.
        palette: false,
        enabled: () => movable() !== null && now()?.locked === false,
        run: () => {
          const { piece, name } = movable()!;
          void moveTo(core, view, piece, number, t('plates.did.to', { piece: name, plate: number }));
        },
      }),
      ...[...new Set(pieces.map(({ part }) => part))].map((part) =>
        actions.register({
          id: `plate.part.${number}.${part}`,
          label: () => 'plates.showPart',
          params: () => ({ ...params(), part: partName(part) }),
          // The part's own action is in the palette, and leads to its plate.
          palette: false,
          pressed: () => plateShown(core, view)?.number === number && partOnPlate(core, view)?.id === part && core.partInView !== null,
          run: () => {
            showPlate(core, view, number);
            void core.selectTarget({ part: { part } }, false);
          },
        }),
      ),
    ];
    function movable(): { piece: PieceView; name: string } | null {
      const plate = plateShown(core, view);
      const piece = pickedPiece(core, view, plate);
      if (!plate || !piece || plate.locked || plate.number === number || waits(core) !== null) return null;
      return { piece, name: pieceName(piece, core) };
    }
  });
  return () => removes.forEach((remove) => remove());
}

/** The words of the button that opens a plate in the slicer in use. */
export const openPlateText = openInSlicerText;

/** Whether `piece` did not come out, in the form that records its plate. */
export function hasFailed(view: View, piece: PieceId): boolean {
  return view.platePrint?.failed.some((one) => pieceKey(one) === pieceKey(piece)) ?? false;
}

/** Notes in the open form whether `piece` came out. */
export function noteCameOut(view: View, piece: PieceId, out: boolean): void {
  const form = view.platePrint;
  if (!form) return;
  const others = form.failed.filter((one) => pieceKey(one) !== pieceKey(piece));
  form.failed = out ? others : [...others, { part: piece.part, copy: piece.copy }];
}
