// The actions of Print prep (spec section 7, "Modes"; F-506, F-903 to
// F-907): its tool bar, its tabs, the rows of its lists, and recording a
// print and what went wrong with it, which every mode can. Each is a registered action, so the palette
// lists it (NF-20). `record_print` is a tool no model may call, and the
// right-click menu offers none a model may not (AC-23): these actions and
// the form they open are the only way to it.
import type { Actions } from './actions';
import type { PartView, PrintView } from './core';
import type { CoreState } from './core-state.svelte';
import { openCalibrationOf } from './fits';
import { t, type MessageKey } from './i18n/index.svelte';
import { partName } from './names.svelte';
import { printsInPieces } from './pieces';
import { piecesOf } from './plates';
import { PHOTO_KINDS, isFailure, isLastGo, wrongLabel } from './print-failure';
import { askedPrint, canOrient, needOf, partShown, plateShown, printedElsewhere } from './print-prep';
import { isMade, notMadeTitle } from './references';
import { registerSplitButton } from './split-actions';
import type { PrintForm, View } from './view.svelte';

/** The most pieces of a part one record holds (Appendix A, 2.16). */
const MAX_PIECES = 300;

/** The number of pieces in the open form, `null` for a part the project needs once, or `NaN` for what is no such number (F-511). */
export function typedPieces(core: CoreState, { part, pieces }: PrintForm): number | null {
  if ((piecesOf(core, part)?.needed ?? 1) <= 1) return null;
  const count = /^\d+$/.test(pieces.trim()) ? Number(pieces) : Number.NaN;
  return count >= 1 && count <= MAX_PIECES ? count : Number.NaN;
}

/** Opens the form that records a print of `part`, and puts the part in view first: the form shows with it in every mode. */
async function startRecording(core: CoreState, view: View, part: string): Promise<void> {
  if (core.partInView?.id !== part) await core.selectTarget({ part: { part } }, false);
  const { needed, printed } = piecesOf(core, part) ?? { needed: 1, printed: 0 };
  view.recording = { ...emptyForm(core, part), pieces: String(Math.max(1, needed - printed)) };
  view.showPrints();
}

/** The form that records a print of `part`, with nothing said yet. */
function emptyForm(core: CoreState, part: string): PrintForm {
  return {
    part,
    folder: core.project?.folder ?? '',
    record: null,
    result: 'ok',
    cause: null,
    photo: null,
    picking: false,
    photoFailure: null,
    pieces: '1',
    note: '',
    sending: false,
    answer: null,
    opened: true,
  };
}

/** Opens the form that says what went wrong with a print that is recorded, with what its record says (F-907). */
async function startReporting(core: CoreState, view: View, part: string, print: PrintView): Promise<void> {
  if (core.partInView?.id !== part) await core.selectTarget({ part: { part } }, false);
  const { id: record, result, failure, note } = print;
  view.recording = { ...emptyForm(core, part), record, result, cause: failure?.cause ?? null, photo: failure?.photo?.file ?? null, note: note ?? '' };
  view.showPrints();
}

/** The call the open form sends, or `null` while it says too little. */
function callOf(core: CoreState, form: PrintForm): { tool: string; input: Record<string, unknown> } | null {
  const { part, record, cause } = form;
  const note = form.note.trim();
  const said = { ...(note ? { note } : {}) };
  const photo = isFailure(cause) && form.photo !== null ? { photo: form.photo } : {};
  // The form has the record's note, so an empty field takes it away.
  if (record !== null) return cause === null ? null : { tool: 'report_failure', input: { record, cause, ...photo, note } };
  const pieces = typedPieces(core, form);
  if (Number.isNaN(pieces)) return null;
  // F-907: a part that does not fit did come out.
  const failed = form.result === 'failed' && cause !== 'does_not_fit';
  const failure = failed && isFailure(cause) ? { failure: { cause, ...photo } } : {};
  const input = { part, result: failed ? 'failed' : 'ok', ...failure, ...(pieces !== null ? { piece_count: pieces } : {}), ...said };
  return { tool: 'record_print', input };
}

/** Sends the open form as one hand edit, so it is one undo step (F-107), and goes on with what went wrong (F-907). */
async function record(core: CoreState, view: View): Promise<void> {
  const form = view.recording;
  if (!form || form.sending) return;
  const call = callOf(core, form);
  if (!call) return;
  form.sending = true;
  const { part, cause, result } = form;
  const params = { part: partName(part) };
  const label = form.record !== null ? t('printFailure.label', params) : t(call.input.result === 'ok' ? 'prints.labelOk' : 'prints.labelFailed', params);
  const done = await core.edit(call.tool, call.input, label);
  form.sending = false;
  // The answer is for the form that sent it, not one opened since.
  if (view.recording !== form) return;
  if (!done?.ok) {
    form.answer = done;
    return;
  }
  view.recording = null;
  const print = Number(done.measure.record);
  if (form.record === null && result === 'ok') return;
  if (cause === 'does_not_fit') view.show({ part, print });
  else if (cause !== null && nothingWaits(core)) void core.fixPrint(print);
}

/** Whether the core can look for changes now: it tries them on the model as it stands. */
const nothingWaits = (core: CoreState) => core.pending === 0 && core.pendingChange === null && core.chat.turn === null;

/** Lets the user pick the photo for the open form. The core keeps a smaller copy of it in the project (F-907). */
async function pickPhoto(core: CoreState, view: View): Promise<void> {
  const form = view.recording;
  if (!form || form.picking) return;
  form.picking = true;
  form.photoFailure = null;
  const answer = await core.pickPhoto(t('printFailure.photoPick'), t('printFailure.photoKinds', { kinds: PHOTO_KINDS }));
  form.picking = false;
  if (answer === null) return;
  if ('code' in answer) form.photoFailure = answer;
  else form.photo = answer.file;
}

/** Registers what acts on the part in view, the tabs and the record form's buttons. */
export function registerPrintActions(actions: Actions, core: CoreState, view: View): void {
  const part = () => partShown(core, view);
  const params = () => ({ part: partName(part()?.id ?? '') });
  const checks = () => core.checks.find((c) => c.part === part()?.id);
  const noPart = (why: MessageKey | null): MessageKey | null => (part() ? why : core.parts.length > 0 ? 'prep.whyPickPart' : 'prep.whyNoPart');

  // F-506: the ways to lie are on the Checks tab, side by side.
  const cannotOrient = () => noPart(canOrient(checks()) ? null : 'prep.whyNoOrient');
  actions.register({
    id: 'prep.orient',
    label: () => 'prep.orient',
    title: () => (part() ? 'prep.orientTitle' : 'prep.orient'),
    params,
    enabled: () => cannotOrient() === null,
    why: cannotOrient,
    run: () => view.show({ part: part()!.id, check: 'orientation' }),
  });
  registerSplitButton(actions, core, view);
  const cannotReport = () => noPart(askedPrint(part()) ? null : printedElsewhere(part()) ? 'prep.whyPrintAgain' : 'prep.whyNoReport');
  actions.register({
    id: 'prep.report',
    label: () => 'prep.report',
    title: () => (part() ? 'prep.reportTitle' : 'prep.report'),
    params,
    enabled: () => cannotReport() === null,
    why: cannotReport,
    run: () => view.show({ part: part()!.id, print: askedPrint(part())!.id }),
  });

  // F-800: the picker of the target the plate and the card name.
  const choose = () => (part() ? `target.choose.${part()!.id}` : 'target.choose');
  actions.register({
    id: 'prep.target',
    label: () => 'prep.changeTarget',
    title: () => (part() ? 'target.chooseOf' : 'target.choose'),
    params,
    // The picker has its own actions in the palette.
    palette: false,
    run: () => void (actions.has(choose()) && actions.run(choose())),
  });
  // F-501: the coupon of the printer and material the card names.
  const made = () => (part() ?? core.project)?.made_for?.target ?? null;
  actions.register({
    id: 'prep.coupon',
    label: () => 'fits.coupon',
    title: () => 'fits.couponTitle',
    // The Checks tab has the same button, for the palette too.
    palette: false,
    enabled: () => made() !== null,
    run: () => {
      const target = made();
      if (target) view.openCalibration(target.printer.id, target.material.id);
    },
  });
  // The piece of the coupon that the part's calibration still waits for.
  const rest = () => {
    const flag = core.checks.find((row) => row.part === part()?.id)?.fits;
    return flag ? openCalibrationOf(flag) : null;
  };
  actions.register({
    id: 'prep.rest',
    label: () => `fits.rest.${rest()?.piece ?? 'steel'}`,
    title: () => `fits.restTitle.${rest()?.piece ?? 'steel'}`,
    // The Checks tab has the same button, for the palette too.
    palette: false,
    enabled: () => rest() !== null,
    run: () => {
      const pair = rest();
      if (pair) view.openCalibration(pair.printer, pair.material, pair.piece);
    },
  });
  // F-510: what a print costs waits for the price of the part's material.
  actions.register({
    id: 'prep.price',
    label: () => (made() ? 'slicing.setPrice' : 'slicing.setAPrice'),
    title: () => (made() ? 'slicing.setPriceTitle' : 'slicing.setAPrice'),
    params: () => ({ material: made()?.material.name ?? '' }),
    enabled: () => made() !== null,
    run: () => {
      const target = made();
      if (target) view.openPrice(target.material.id);
    },
  });
  // Where no slicer was found, the settings say which ones the app knows.
  actions.register({
    id: 'slicing.settings',
    label: () => 'slicing.lookSettings',
    title: () => 'slicing.lookSettingsTitle',
    palette: false,
    run: () => view.openSettings('printers'),
  });
  actions.register({
    id: 'slicing.again',
    label: () => 'slicing.again',
    title: () => 'slicing.againTitle',
    enabled: () => core.slicing.on && core.slicing.parts.length > 0,
    run: () => void core.sliceAgain(),
  });
  // The one click that moves the part to its calibration is in its row of the Checks tab.
  actions.register({
    id: 'prep.fits',
    label: () => 'fits.apply',
    title: () => 'prep.fitsTitle',
    palette: false,
    enabled: () => part() !== null,
    run: () => view.show({ part: part()!.id, check: 'fits' }),
  });

  // The tabs of the panel on the right, and the print records below the model.
  actions.register({
    id: 'prep.showFit',
    label: () => 'prep.tab.fit',
    title: () => 'prep.tab.fitTitle',
    pressed: () => view.showsFit,
    run: () => {
      view.mode = 'print';
      view.showPrints();
    },
  });
  actions.register({
    id: 'prep.showAssistant',
    // Behind another tab, this one says that the assistant waits for the user.
    label: () => ((view.showsFit || view.showsOptimize) && core.chat.waiting !== null ? 'prep.tab.assistantWaits' : 'panel.assistant'),
    palette: false,
    pressed: () => !view.showsFit && !view.showsOptimize,
    run: () => view.showAssistant(),
  });
  actions.register({
    id: 'checks.showPrints',
    label: () => 'records.tab',
    title: () => 'records.show',
    pressed: () => view.shownTab === 'prints',
    run: () => {
      view.mode = 'print';
      view.bottomTab = 'prints';
      view.expand('checks');
    },
  });

  actions.register({
    id: 'print.record.submit',
    label: () => (view.recording?.record != null ? 'printFailure.save' : 'prints.record'),
    palette: false,
    enabled: () => view.recording !== null && !view.recording.sending && !view.recording.picking && callOf(core, view.recording) !== null,
    run: () => void record(core, view),
  });
  actions.register({
    id: 'print.record.cancel',
    label: () => 'prints.cancel',
    palette: false,
    enabled: () => view.recording !== null,
    run: () => (view.recording = null),
  });
  // F-907: the photo of a print that went wrong.
  actions.register({
    id: 'print.photo.pick',
    label: () => (view.recording?.photo == null ? 'printFailure.photoAdd' : 'printFailure.photoAnother'),
    palette: false,
    enabled: () => view.recording !== null && !view.recording.picking && !view.recording.sending,
    run: () => void pickPhoto(core, view),
  });
  actions.register({
    id: 'print.photo.remove',
    label: () => 'printFailure.photoRemove',
    palette: false,
    enabled: () => view.recording?.photo != null && !view.recording.sending,
    run: () => {
      if (view.recording) view.recording.photo = null;
    },
  });
}

/** Registers what the user can do about the newest print of `part`: say what went wrong with it, and look for what to change (F-907). */
function registerLastGo(actions: Actions, core: CoreState, view: View, part: PartView, print: PrintView): (() => void)[] {
  const params = () => ({ part: partName(part.id) });
  const says = actions.register({
    id: `print.wrong.${print.id}`,
    label: () => wrongLabel(print),
    title: () => 'printFailure.titleOf',
    params,
    // The form of a print is open already.
    enabled: () => view.recording === null,
    run: () => void startReporting(core, view, part.id, print),
  });
  if (!print.failure) return [says];
  const answers = actions.register({
    id: `print.answer.${print.id}`,
    label: () => 'printFailure.find',
    title: () => 'printFailure.findOf',
    params,
    enabled: () => nothingWaits(core),
    why: () => (nothingWaits(core) ? null : 'printFailure.whyBusy'),
    run: () => void core.fixPrint(print.id),
  });
  return [says, answers];
}

/** Registers "Mark as printed…" and the row of each part, and the row of each print, and returns what takes them out again. */
export function registerPrintRows(actions: Actions, core: CoreState, view: View): () => void {
  const notMade = (id: string) => core.parts.find((part) => part.id === id && !isMade(part));
  /** Why no print of the part can be recorded: nobody prints it, or its pieces print one by one (F-803). */
  const notPrinted = (id: string): MessageKey | null => {
    const part = notMade(id);
    return part ? notMadeTitle(part) : printsInPieces(core, id) ? 'split.whyPieces' : null;
  };
  const removes = core.parts.flatMap(({ id, prints }) => [
    actions.register({
      id: `print.record.${id}`,
      label: () => 'prints.mark',
      title: () => 'prints.markOf',
      params: () => ({ part: partName(id) }),
      // Nothing of a file to design around or of a bought component is printed (F-704, F-404).
      enabled: () => notPrinted(id) === null,
      why: () => notPrinted(id),
      run: () => void startRecording(core, view, id),
    }),
    // A click shows the part on its plate, and the fit report of a printed
    // one, or why it cannot be given on the print there is.
    actions.register({
      id: `prep.part.${id}`,
      label: () => 'prep.showPart',
      params: () => ({ part: partName(id) }),
      // A plate that shows has a row of its own for the part.
      pressed: () => partShown(core, view)?.id === id && plateShown(core, view) === null,
      run: () => {
        view.mode = 'print';
        // The start page's next step leads here too (F-901).
        view.planOpen = false;
        void core.selectTarget({ part: { part: id } }, false);
        const part = core.parts.find((p) => p.id === id);
        if (part && needOf(part) === 'report') view.showPrints();
      },
    }),
    ...prints.map(({ id: print }) =>
      actions.register({
        id: `prep.record.${print}`,
        label: () => 'records.showPrint',
        params: () => ({ part: partName(id) }),
        palette: false,
        run: () => void core.selectTarget({ part: { part: id } }, false).then(() => view.show({ part: id, print })),
      }),
    ),
  ]);
  const goes = core.parts.flatMap((part) => part.prints.filter((print) => isLastGo(part, print)).flatMap((print) => registerLastGo(actions, core, view, part, print)));
  return () => [...removes, ...goes].forEach((remove) => remove());
}
