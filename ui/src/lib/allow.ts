// What the Allow card says (F-209, NF-12): what the assistant, or a program
// from outside, wants to do, in the app's own words. The model wrote the
// call, and a project may come from elsewhere. So a name that is not one of
// the app's own stands in quotes, which it cannot hold itself, and no such
// text reads as the app's words (F-810).
import type { ChatConfirming, MadeFor, MaterialsView, Named, PrintersView, RuleView, TargetChange, TargetView } from './core';
import { t } from './i18n/index.svelte';
import { partName } from './names.svelte';
import { ruleAsked } from './starting-layout';
import { nozzleLabel } from './target';

/** What the sentences need beside the call. */
export interface Around {
  /** The program from outside whose call it is, or `null` for the assistant (F-310). */
  program: string | null;
  /** The call is a step of a build, which the user accepts or rejects at its end. */
  building: boolean;
  /** The slicer in use, by name. */
  slicer: string | null;
  /** The rules of the project's layout (F-413). */
  rules: readonly Pick<RuleView, 'id' | 'text'>[];
  /** {@link ownNames} of the library. */
  own: ReadonlySet<string>;
}

export interface Asked {
  text: string;
  /** The text says all that the call does, so the call itself can stay folded. */
  whole: boolean;
}

/** The names the app has for printers, plates and materials. Those of an imported printer came from a slicer's file, so they are not among them. */
export function ownNames({ printers }: Pick<PrintersView, 'printers'>, { materials }: Pick<MaterialsView, 'materials'>): Set<string> {
  const profiles = printers.flatMap(({ origin, profile }) => (origin === 'built_in' && profile ? [profile] : []));
  return new Set([
    ...profiles.flatMap((profile) => [profile.name, ...profile.plates.map((plate) => plate.name)]),
    ...materials.flatMap(({ values }) => (values ? [values.name] : [])),
  ]);
}

/** What the user allows with a click on Allow. */
export function asked({ tool, input, why, targets }: ChatConfirming, around: Around): Asked {
  const who = around.program ?? t('chat.confirmWho');
  const name = tool.split('@')[0];
  const { part, refresh } = (input ?? {}) as { part?: unknown; refresh?: unknown };
  const id = typeof part === 'string' && /^[a-z][a-z0-9_]{0,63}$/.test(part) ? part : null;

  if (name === 'open_in_slicer' && id !== null) {
    // A plain request opens the part as it is; a build has its own version.
    const text = t(around.building ? 'chat.confirmSlicerBuild' : 'chat.confirmSlicer', { who, part: partShown(id), slicer: around.slicer ?? t('chat.yourSlicer') });
    return { text, whole: true };
  }
  if (name === 'delete_part' && id !== null) return { text: t('chat.confirmDelete', { who, part: partShown(id) }), whole: true };
  if (name === 'set_target' && (id !== null || part === undefined)) return targetAsked(who, id, refresh === true, targets, around.own);
  if (name === 'apply_calibration') return calibrationAsked(who, targets, around.own);
  // The reason to let go of a rule stands in the call alone.
  const rule = ruleAsked(who, tool, input, around.rules);
  if (rule !== null) return { text: rule, whole: false };
  if (why === 'risky') return { text: t('chat.confirmRisky', { tool, who }), whole: false };
  return { text: t(around.program === null ? 'chat.confirmOutside' : 'chat.confirmProgram', { tool, who }), whole: false };
}

/** What a call of `set_target` changes, by what the core worked out for it. */
function targetAsked(who: string, named: string | null, refresh: boolean, targets: readonly TargetChange[], own: ReadonlySet<string>): Asked {
  const why = t('chat.confirmTarget.why');
  // New values of the target a part shares with the project change the project's.
  const change = targets.find((one) => one.part === named) ?? targets[0];
  const part = change ? change.part : named;
  const what = { who, part: part === null ? '' : partShown(part) };
  // The tool would refuse the call, or it changes nothing: the call says what it asks for.
  if (!change?.after?.target) return { text: `${t(part === null ? 'chat.confirmTarget.project' : 'chat.confirmTarget.part', what)} ${why}`, whole: false };

  const [was, now] = [change.before?.target ?? null, change.after.target];
  const [before, after] = [was ? pieces(was, own) : [], pieces(now, own)];
  const moved = (line: string[], other: string[]) => line.filter((piece, i) => piece !== other[i]).join(' · ');
  const sizes = { ...what, now: moved(after, before), was: moved(before, after) };
  const values = sizes.now === '' && change.before?.own === change.after.own;
  const text = values
    ? t(part === null ? 'chat.confirmTarget.projectValues' : 'chat.confirmTarget.partValues', { ...what, now: after.join(' · ') })
    : choicesText(part, change.before, change.after, sizes);
  return { text: [text, ...(refresh && !values ? [t('chat.confirmTarget.values')] : []), why].join(' '), whole: true };
}

/** The sentence for other choices, or for a part that starts or ends to follow the project. */
function choicesText(part: string | null, before: MadeFor | null, after: MadeFor, sizes: { who: string; part: string; now: string; was: string }): string {
  if (part !== null && before?.own && !after.own) return t(sizes.now === '' ? 'chat.confirmTarget.followSame' : 'chat.confirmTarget.follow', sizes);
  if (sizes.now === '') return t('chat.confirmTarget.own', sizes);
  if (sizes.was === '') return t(part === null ? 'chat.confirmTarget.projectNew' : 'chat.confirmTarget.partNew', sizes);
  return t(part === null ? 'chat.confirmTarget.projectChange' : 'chat.confirmTarget.partChange', sizes);
}

/** What a call of `apply_calibration` moves (F-501, F-904). */
function calibrationAsked(who: string, targets: readonly TargetChange[], own: ReadonlySet<string>): Asked {
  const moved = targets.flatMap(({ after }) => (after?.target ? [after.target] : []));
  if (moved.length === 0) return { text: t('chat.confirmCalibrationAny', { who }), whole: false };
  const once = (texts: string[]) => [...new Set(texts)].join(', ');
  const what = once(moved.map(({ printer, material }) => `${called(printer, own)} · ${called(material, own)}`));
  const fits = once(moved.map(({ calibrated }) => t(calibrated ? 'change.fits.calibrated' : 'change.fits.corrected')));
  return { text: t('chat.confirmCalibration', { who, what, fits }), whole: true };
}

/** A target's choices in the order of its "made for" line. */
function pieces(target: TargetView, own: ReadonlySet<string>): string[] {
  return [called(target.printer, own), nozzleLabel(target.nozzle_mm, target.nozzle_material, t), called(target.material, own), called(target.plate, own)];
}

/** A printer, plate or material by its name: in quotes unless it is one of the app's own. */
function called({ id, name }: Named, own: ReadonlySet<string>): string {
  return own.has(name) ? name : t('chat.confirmName', { name: quotable(name, id) });
}

/** A part's name for a sentence that puts it in quotes. */
function partShown(id: string): string {
  return quotable(partName(id), id);
}

/** A name that can stand in quotes: one that holds quotes or lines of its own gives way to its id. */
function quotable(name: string, id: string): string {
  return [name, id].find((text) => text !== '' && !/["“”„«»\p{C}\p{Zl}\p{Zp}]/u.test(text)) ?? '…';
}
