// "Optimize for printing" in words (F-505, F-506): the ways to lie the core
// tried, each change with its reason, what it leaves alone, and what a print
// takes before and after. The core finds and counts; this only words it in
// the UI's language (NF-19). Names come from the model and show as text
// (F-810).
import { chatHeld } from './chats';
import type { CheckResult, FixAction, LeftAlone, OptimizeChange, OptimizeChoice, OptimizeView, OrientationWay, PartChecks, PartSlicing } from './core';
import type { CoreState } from './core-state.svelte';
import { capitalised } from './fits';
import { fixable, fixText, listed, numberText } from './fixes';
import { t, type MessageKey } from './i18n/index.svelte';
import { featureName, partName } from './names.svelte';
import { printsInPieces } from './pieces';
import { canOrient } from './print-prep';
import { wayNote, wayText } from './orientation';
import { filament, printTime, sliceState } from './slicing';

/** Why the app cannot look for the best way to print `part` now, or `null` when it can. */
export function cannotOptimize(core: CoreState, part: string): MessageKey | null {
  if (printsInPieces(core, part)) return 'split.whyPieces';
  if (!canOrient(core.checks.find((row) => row.part === part))) return 'prep.whyNoOrient';
  // Its own preview is the way back to it.
  if (isUnderway(core, part)) return null;
  return chatHeld(core.chat) ?? core.waits;
}

/** Whether the app looks for the best way to print `part`, or has found one. A search that ended with none is over. */
export function isUnderway(core: CoreState, part: string): boolean {
  const found = core.optimize;
  return found?.part === part && (found.searching || found.choices.length > 0);
}

/** The choice the user picked, once the search has ended. */
export function pickedChoice(view: OptimizeView): OptimizeChoice | null {
  return view.searching ? null : (view.choices[view.picked] ?? null);
}

/** How many things Apply does: the changes that are kept, and turning the part. */
export function changeCount(view: OptimizeView): number {
  const choice = pickedChoice(view);
  return choice ? view.kept.length + Number(choice.turned) : 0;
}

/** Whether the part prints well as it is: it lies best, and the checks find nothing. */
export function isGood(view: OptimizeView): boolean {
  const best = view.searching ? undefined : view.choices[view.best];
  return best !== undefined && !best.needed && best.open.length === 0;
}

/** A way to lie, as the row to pick it says it. */
export function choiceText({ turned, way }: OptimizeChoice): string {
  return capitalised(t(turned ? 'orientation.lay' : 'optimize.asItLies', { way: wayText(way) }));
}

/** What a way comes to with its changes: its points, and what is left of the support and the findings. */
export function choiceNote({ after, open }: OptimizeChoice): string {
  const score = t('optimize.points', { points: Math.round(after.score) });
  const rest = open.length === 0 ? null : open.length === 1 ? t('optimize.staysOne') : t('optimize.stays', { count: open.length });
  return [score, wayNote(after), rest].filter((text) => text !== null).join(' · ');
}

const REASONS: Partial<Record<FixAction['kind'], MessageKey>> = {
  roof: 'optimize.why.roof',
  chamfer: 'optimize.why.chamfer',
  thicker: 'optimize.why.thicker',
  bridge: 'optimize.why.bridge',
  round: 'optimize.why.round',
  foot: 'optimize.why.foot',
};

/** What a change is good for. */
export function changeReason(change: OptimizeChange): string | null {
  if (change.kind === 'round' && change.bevel) return t('optimize.why.bevel');
  const reason = REASONS[change.kind];
  return reason ? t(reason) : null;
}

const SIZES: Record<string, MessageKey> = {
  width: 'fix.size.width',
  length: 'fix.size.length',
  d: 'fix.size.diameter',
  across_flats: 'fix.size.acrossFlats',
  corner_radius: 'fix.size.cornerRadius',
  thickness: 'fix.size.thickness',
  height: 'fix.size.height',
  depth: 'fix.size.depth',
};

/** What stays as it is, and why, in one sentence. */
export function leftText(part: string, left: LeftAlone): string {
  const parts = (ids: string[]) => listed(ids.map(partName));
  switch (left.kind) {
    case 'shared': {
      const name = t(SIZES[left.field] ?? 'fix.size.distance', { feature: featureName(part, left.feature) });
      const words = { name, mm: numberText(left.mm), expression: left.expression, parts: parts(left.parts) };
      if (left.parts.length === 0) return t('optimize.left.places', words);
      return t(left.parts.length === 1 ? 'optimize.left.sharedOne' : 'optimize.left.shared', words);
    }
    case 'moves':
      return t('optimize.left.moves', { change: fixText(part, left.change, t), parts: parts(left.parts) });
    case 'clashes':
      return t('optimize.left.clashes', { change: fixText(part, left.change, t) });
    case 'fitted':
      return t('optimize.left.fitted', { features: listed(left.features.map((feature) => featureName(part, feature))) });
    case 'corner':
      return t(left.washer ? 'optimize.left.washer' : 'optimize.left.corner', { a: left.faces[0], b: left.faces[1] });
    case 'foot':
      return t('optimize.left.foot');
  }
}

/** One row of "Before and after". `after` is `null` while no change is in the preview, and `better` says which way it went. */
export interface Fact {
  id: 'time' | 'filament' | 'support' | 'findings';
  label: MessageKey;
  before: string;
  after: string | null;
  better: boolean;
}

/** A value the app still works out. */
const WAITING = '…';

/** The findings nobody accepted. `null` while the checks still run. */
function findingsOf(row: PartChecks | undefined): CheckResult[] | null {
  if (row?.state !== 'checked' || row.error !== null) return null;
  return row.results.filter((result) => fixable(result) && !row.accepted.some(({ check }) => check === result.check));
}

function wayNow(row: PartChecks | undefined): OrientationWay | undefined {
  return row?.orientation.ways.find((way) => way.chosen);
}

/**
 * What the print takes before and after, from what the core knows of the part
 * and of the preview: the slicer's time and filament (F-510), the support as
 * the slicer weighs it or as the app estimates its volume, and how many print
 * checks found something. A row without a number to compare is left out.
 */
export function facts(core: CoreState, { part, previewing }: OptimizeView): Fact[] {
  const of = <T extends { part: string }>(rows: T[] | undefined) => rows?.find((row) => row.part === part);
  const change = previewing ? core.pendingChange : null;
  const [checked, sliced] = [of(core.checks), of(core.slicing.parts)];
  // What the preview leaves as it is has no row of its own there.
  const [checkedThen, slicedThen] = [of(change?.checks) ?? checked, of(change?.slicing) ?? sliced];
  const found: Fact[] = [];
  const add = (id: Fact['id'], label: MessageKey, was: number | null | undefined, now: number | null | undefined, text: (n: number) => string): void => {
    const show = (n: number | null | undefined) => (n == null ? WAITING : text(n));
    found.push({ id, label, before: show(was), after: previewing ? show(now) : null, better: was != null && now != null && now < was });
  };
  const number = (row: PartSlicing | undefined, key: 'time_s' | 'grams' | 'support_grams') => row?.sliced?.[key];
  const slices = (row: PartSlicing | undefined) => row !== undefined && sliceState(row) !== 'failed';
  const none = (text: (n: number) => string) => (n: number) => (n < 0.05 ? t('slicing.noSupport') : text(n));
  if (slices(sliced) && slices(slicedThen)) {
    add('time', 'slicing.time', number(sliced, 'time_s'), number(slicedThen, 'time_s'), printTime);
    add('filament', 'slicing.filament', number(sliced, 'grams'), number(slicedThen, 'grams'), filament);
    add('support', 'slicing.supports', number(sliced, 'support_grams'), number(slicedThen, 'support_grams'), none(filament));
  } else {
    const volume = (row: PartChecks | undefined) => wayNow(row)?.support_mm3;
    const text = none((cm3) => t('optimize.volume', { volume: numberText(Math.round(cm3 * 10) / 10) }));
    const inCm3 = (mm3: number | undefined) => (mm3 === undefined ? undefined : mm3 / 1000);
    add('support', 'slicing.supports', inCm3(volume(checked)), inCm3(volume(checkedThen)), text);
  }
  add('findings', 'optimize.findings', findingsOf(checked)?.length, findingsOf(checkedThen)?.length, String);
  return found;
}

/** What the checks still find once Apply is pressed; `null` while they run. */
export function findingsThen(core: CoreState, { part, previewing }: OptimizeView): CheckResult[] | null {
  const now = core.checks.find((row) => row.part === part);
  const then = previewing ? core.pendingChange?.checks.find((row) => row.part === part) : undefined;
  return findingsOf(then ?? now);
}
