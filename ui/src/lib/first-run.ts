// The first-run guide (spec section 7, "First run"; NF-18, AC-16): from the
// first start to a motor mount the user can print, in four steps: printer,
// model, first part, fit coupon. The core keeps only whether the guide is
// open and how long the first part took. What each step still needs is read
// from the slices here, so the guide follows whatever the user does, also
// outside it.
import type { Actions } from './actions';
import type { ModelProvider, PartView } from './core';
import type { CoreState } from './core-state.svelte';
import { locale, t } from './i18n/index.svelte';
import { cutOff } from './project-actions';
import type { View } from './view.svelte';

export const GUIDE_STEPS = ['printer', 'model', 'part', 'coupon'] as const;
export type GuideStep = (typeof GUIDE_STEPS)[number];

/** The slices the guide reads. */
export type GuideFacts = Pick<
  CoreState,
  'chat' | 'checks' | 'fits' | 'firstRun' | 'keys' | 'models' | 'parts' | 'printers' | 'privacy' | 'project'
>;

/**
 * The first part, in mm: a flat mount for a 28 mm brushless outrunner, a
 * common size for RC cars and planes, whose M3 screws sit 16 mm and 19 mm
 * apart. The numbers are written into the request, so the user sees and can
 * change each one; no tool takes them from here. The size of the screw holes
 * is not among them: it comes from the fit table (AD-04).
 *
 * The screw pattern is the A2212's and the PropDrive 2836's:
 * https://cdn.shopify.com/s/files/1/0798/6901/8399/files/a2212-brushless-motor.pdf
 * https://hobbyking.com/propdrive-v2-2836-3000kv-brushless-outrunner-motor.html
 */
export const FIRST_MOUNT = {
  motor: 28,
  length: 50,
  width: 40,
  thick: 4,
  /** The hole for the shaft and the boss around it. */
  shaft: 7,
  /** The motor's screws from the middle: half of 16 mm and of 19 mm. */
  along: 8,
  across: 9.5,
  /** The screws that hold the mount down, from both edges of each corner. */
  edge: 5,
} as const;

/** The request for the first part, as the guide writes it into the message box. */
export function mountRequest(): string {
  const number = new Intl.NumberFormat(locale());
  const sizes = Object.entries(FIRST_MOUNT).map(([name, mm]) => [name, number.format(mm)]);
  return t('firstRun.request', Object.fromEntries(sizes) as Record<string, string>);
}

/** Why the model in use cannot build the first part yet, or `null` when it can. */
export type ModelGap = 'none' | 'local_only' | 'no_key' | 'signed_out' | 'refused' | 'checking' | 'no_tools';

/** What the model in use still needs (F-300, F-302, F-304, F-306, F-313). */
export function modelGap({ chat, keys, models, privacy }: GuideFacts): ModelGap | null {
  const { provider } = models;
  if (provider && cutOff(models, provider, privacy.local_only)) return 'local_only';
  if (chat.model === null) return 'none';
  if (provider === 'anthropic' && keys.providers.find((k) => k.provider === provider)?.saved === false) return 'no_key';
  if (provider === 'claude_code' && models.claude_code.signed_in === false) return 'signed_out';
  if (provider && models[provider].capabilities?.error) return 'refused';
  // Until detection answers, a wrong key or a model without tools would
  // pass for one that can build (F-302).
  if (provider && models[provider].capabilities?.detected === false) return 'checking';
  return chat.abilities.tools ? null : 'no_tools';
}

/** The way to a model the guide offers first: the one in use, or the one that needs least. */
export function firstWay({ models, privacy }: GuideFacts): ModelProvider {
  if (models.provider) return models.provider;
  if (privacy.local_only) return 'openai_compatible';
  return models.claude_code.found ? 'claude_code' : 'anthropic';
}

const isPrintable = (part: PartView) => ['print_ready', 'printed', 'fit_confirmed'].includes(part.lifecycle.status);

/** When a part got its first feature, in UTC (F-207). The core lists parts by name, which says nothing of their age. */
const begun = (part: PartView) => part.features.reduce((first, { intent }) => (intent && (!first || intent.at < first) ? intent.at : first), '');

/** The first part, once it has geometry: one that can be printed, or the newest. */
export function firstPart({ parts }: GuideFacts): PartView | null {
  const built = parts.filter((part) => part.features.length > 0);
  const newest = built.reduce<PartView | null>((last, part) => (last && begun(part) < begun(last) ? last : part), null);
  return parts.find(isPrintable) ?? newest;
}

/**
 * Where the first part stands, by what the user does next: open a project,
 * connect a model, send the request, answer the assistant's questions,
 * approve its plan, allow a call, wait, accept the change, look at a check's
 * finding or at why a check could not run, or export the part for the slicer.
 * `done` once it can be printed.
 */
export type MountStage =
  | 'project'
  | 'model'
  | 'ask'
  | 'answer'
  | 'plan'
  | 'allow'
  | 'wait'
  | 'accept'
  | 'checking'
  | 'unchecked'
  | 'fix'
  | 'save'
  | 'done';

const WAITING: Record<NonNullable<CoreState['chat']['waiting']>, MountStage> = {
  answers: 'answer',
  approval: 'plan',
  project_plan: 'plan',
  confirmation: 'allow',
  review: 'accept',
  run: 'accept',
};

export function mountStage(facts: GuideFacts): MountStage {
  const { chat, project } = facts;
  if (project === null) return facts.firstRun.printable_s === null ? 'project' : 'done';
  if (chat.turn !== null) return 'wait';
  if (chat.waiting !== null) return WAITING[chat.waiting];
  const part = firstPart(facts);
  // A message waits for detection on its own, so the request needs no answer yet.
  if (part === null) return ready(modelGap(facts)) ? 'ask' : 'model';
  if (isPrintable(part)) return 'done';
  const { blockers } = part.lifecycle.next;
  // A check that waits comes back on its own; a finding, a part that does
  // not rebuild and a missing target need the user.
  if (blockers.some((b) => !['building', 'unchecked'].includes(b.kind))) return 'fix';
  if (blockers.length === 0) return 'save';
  // A check that failed or whose worker stopped runs again only once the
  // part changes, so waiting for it would never end.
  const stopped = facts.checks.some((c) => c.part === part.id && c.state !== 'checking' && c.error !== null);
  return stopped && blockers.every((b) => b.kind === 'unchecked') ? 'unchecked' : 'checking';
}

/** Whether the model can take a request: nothing is missing, or detection still asks. */
const ready = (gap: ModelGap | null) => gap === null || gap === 'checking';

/** The printer and material the coupon is printed with: those of the first part. */
export function couponPair(facts: GuideFacts): { printer: string; material: string } {
  const target = (firstPart(facts)?.made_for ?? facts.project?.made_for)?.target;
  const { materials, printers } = facts.fits;
  const known = <T extends { id: string }>(list: T[], id: string | undefined) => list.find((x) => x.id === id)?.id;
  return {
    printer: known(printers, target?.printer.id) ?? facts.printers.default,
    material: known(materials, target?.material.id) ?? materials[0]?.id ?? '',
  };
}

/** Whether the coupon's results for the first part's printer and material are in (F-501). */
export function calibrated(facts: GuideFacts): boolean {
  const { printer, material } = couponPair(facts);
  return facts.fits.tables.some((x) => x.printer === printer && x.material === material && x.calibrated);
}

/** Whether the calibration can move the first part's holes to the measured fits (F-501). */
export function canMoveFits(facts: GuideFacts): boolean {
  const part = firstPart(facts);
  return facts.checks.some((c) => c.part === part?.id && (c.fits?.ready.length ?? 0) > 0);
}

export function stepDone(step: GuideStep, facts: GuideFacts): boolean {
  switch (step) {
    case 'printer':
      return facts.firstRun.printer_picked;
    case 'model':
      return modelGap(facts) === null;
    case 'part':
      return facts.firstRun.printable_s !== null || mountStage(facts) === 'done';
    case 'coupon':
      return calibrated(facts);
  }
}

/**
 * The step the guide opens at: the first one that is not done, or the last.
 * At the start of the app, detection still asks the model picked before; that
 * is no reason to go back to the model step.
 */
export function firstOpenStep(facts: GuideFacts): GuideStep {
  const done = (step: GuideStep) => (step === 'model' ? ready(modelGap(facts)) : stepDone(step, facts));
  return GUIDE_STEPS.find((step) => !done(step)) ?? 'coupon';
}

/** The minutes the first printable part took, rounded up, so 15 never hides more (AC-16). */
export function minutesTaken(printable_s: number): number {
  return Math.max(1, Math.ceil(printable_s / 60));
}

/** Registers the actions that open and close the guide, for the palette and the settings (NF-20). */
export function registerFirstRunActions(actions: Actions, state: CoreState, view: View): void {
  actions.register({
    id: 'firstRun.open',
    label: () => 'firstRun.open',
    title: () => 'firstRun.openTitle',
    // Open, it can be behind the project's plan (F-901).
    enabled: () => !state.firstRun.open || view.planOpen,
    run: () => {
      if (view.dialog === 'settings') view.closeDialog();
      view.planOpen = false;
      if (!state.firstRun.open) void state.showFirstRun(true);
    },
  });
  actions.register({
    id: 'firstRun.close',
    label: () => 'firstRun.close',
    title: () => 'firstRun.closeTitle',
    enabled: () => state.firstRun.open,
    run: () => void state.showFirstRun(false),
  });
}
