// The actions of Print prep (spec section 7, "Modes"; F-506, F-903 to
// F-906): its tool bar, its tabs, the rows of its lists, and recording a
// print, which every mode can. Each is a registered action, so the palette
// lists it (NF-20). `record_print` is a tool no model may call, and the
// right-click menu offers none a model may not (AC-23): these actions and
// the form they open are the only way to it.
import type { Actions } from './actions';
import type { CoreState } from './core-state.svelte';
import { openCalibrationOf } from './fits';
import { t, type MessageKey } from './i18n/index.svelte';
import { partName } from './names.svelte';
import { printsInPieces } from './pieces';
import { piecesOf } from './plates';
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
  view.recording = {
    part,
    folder: core.project?.folder ?? '',
    result: 'ok',
    pieces: String(Math.max(1, needed - printed)),
    note: '',
    sending: false,
    answer: null,
    opened: true,
  };
  view.showPrints();
}

/** Sends the open form as one hand edit, so it is one undo step (F-107). */
async function record(core: CoreState, view: View): Promise<void> {
  const form = view.recording;
  if (!form || form.sending) return;
  const { part, result } = form;
  const note = form.note.trim();
  const pieces = typedPieces(core, form);
  if (Number.isNaN(pieces)) return;
  form.sending = true;
  const label = t(result === 'ok' ? 'prints.labelOk' : 'prints.labelFailed', { part: partName(part) });
  const done = await core.edit('record_print', { part, result, ...(pieces !== null ? { piece_count: pieces } : {}), ...(note ? { note } : {}) }, label);
  form.sending = false;
  // The answer is for the form that sent it, not one opened since.
  if (view.recording !== form) return;
  if (done?.ok) view.recording = null;
  else form.answer = done;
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
    label: () => 'prints.record',
    palette: false,
    enabled: () => view.recording !== null && !view.recording.sending && !Number.isNaN(typedPieces(core, view.recording)),
    run: () => void record(core, view),
  });
  actions.register({
    id: 'print.record.cancel',
    label: () => 'prints.cancel',
    palette: false,
    enabled: () => view.recording !== null,
    run: () => (view.recording = null),
  });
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
  return () => removes.forEach((remove) => remove());
}
