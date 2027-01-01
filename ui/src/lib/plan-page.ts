// The start page of a project (F-901; spec section 7, "Project plan"): how
// far the parts are, what to do next and for which part, every part by its
// status, and what the assistant cost this month. The core derives each
// status and what holds a part (F-900, AD-14), and says which entries of the
// plan nothing blocks; this file sorts and words them. Names, notes and
// questions show as text (F-810).
import type { CostsView, LifecycleStatus, PartView, PlanItemView, ProjectPlanView, RecentItem } from './core';
import { usedAt } from './chats';
import type { CoreState } from './core-state.svelte';
import { fitOrigin } from './fits';
import { t, type MessageKey } from './i18n/index.svelte';
import { findingsLabel } from './lifecycle';
import { blockerEntries, entryText, type BlockerEntry } from './next-step';
import { needOf, printedElsewhere, printedOn, rowNote, wholePrints } from './print-prep';
import { heldText, short, toBeBuilt } from './project-plan';
import { isMade } from './references';

/** The columns of the page, in the order of the lifecycle. */
export const STATUSES = ['planned', 'modeled', 'checked', 'print_ready', 'printed', 'fit_confirmed'] as const satisfies readonly LifecycleStatus[];

/** A part on the page: an entry of the plan, a part of the project, or both. */
export interface PagePart {
  id: string;
  name: string;
  status: LifecycleStatus;
  item: PlanItemView | null;
  part: PartView | null;
}

/** Every part once: those of the plan in its order, then the ones it does not name. A file to design around is none of them (F-704), and neither is a part that is bought (F-404). */
export function pageParts(plan: ProjectPlanView, parts: readonly PartView[]): PagePart[] {
  const planned = plan.items.filter((item) => !item.task).map((item) => ({ item, part: parts.find((part) => part.id === item.id) ?? null }));
  const toMake = planned.filter(({ part }) => part === null || isMade(part));
  const others = parts.filter((part) => isMade(part) && !planned.some(({ item }) => item.id === part.id)).map((part) => ({ item: null, part }));
  return [...toMake, ...others].map(({ item, part }) => ({
    id: (part ?? item)!.id,
    name: (part ?? item)!.name,
    status: part?.lifecycle.status ?? 'planned',
    item,
    part,
  }));
}

export interface Progress {
  total: number;
  confirmed: number;
  /** Of all parts, the share whose fit is confirmed. It says 100 only when none is left. */
  percent: number;
  /** How many parts stand at each step before that; a step without a part is left out. */
  open: { status: Exclude<LifecycleStatus, 'fit_confirmed'>; count: number }[];
}

export function progressOf(parts: readonly PagePart[]): Progress {
  const at = (status: LifecycleStatus) => parts.filter((part) => part.status === status).length;
  const [total, confirmed] = [parts.length, at('fit_confirmed')];
  const share = total === 0 ? 0 : Math.round((confirmed / total) * 100);
  return {
    total,
    confirmed,
    percent: confirmed < total ? Math.min(share, 99) : share,
    open: STATUSES.filter((status) => status !== 'fit_confirmed')
      .map((status) => ({ status, count: at(status) }))
      .filter(({ count }) => count > 0),
  };
}

/** What there is to do on an entry of the plan that nothing blocks. */
export interface PlanStep {
  /** As a heading: "Report how Receiver box fitted". */
  title: MessageKey;
  params: Record<string, string>;
  /** What the app knows about it; empty for nothing. */
  about: string;
  /** What the button that starts it says, for a part that has a shape. A task and a part to be built have their own buttons. */
  button: MessageKey | null;
  /** Where that button leads: to what holds the part, or to its plate in Print prep. */
  to: BlockerEntry | 'print' | null;
}

const sentences = (...texts: (string | null | undefined)[]): string => texts.filter(Boolean).join(' ');

export function stepOf(core: CoreState, item: PlanItemView): PlanStep {
  const part = item.task ? undefined : core.parts.find((p) => p.id === item.id);
  const step = (title: MessageKey, about = '', button: MessageKey | null = null, to: PlanStep['to'] = null, params = {}): PlanStep => ({
    title,
    params: { name: part?.name ?? item.name, ...params },
    about,
    button,
    to,
  });
  if (item.task) return step('planPage.do.task');
  if (!part || toBeBuilt(item, core.parts)) return step('planPage.do.build');

  const checks = core.checks.find((c) => c.part === part.id);
  const results = checks?.results ?? [];
  // What a print needs shows in Print prep; what waits there holds no print.
  const holds = blockerEntries(part.lifecycle.next.blockers).filter((entry) => entry.kind !== 'print' && entry.kind !== 'building');
  const [first] = holds;
  const reprint = part.lifecycle.outdated ? rowNote(part) : null;
  switch (first?.kind) {
    case 'fixes':
      return step('planPage.do.mend', t('planPage.about.mend'), 'planPage.start.fixes', first);
    case 'target':
      return step('planPage.do.target', t('planPage.about.target'), 'planPage.start.target', first);
    case 'stopped':
      return step('planPage.do.check', t('planPage.about.stopped'), 'planPage.start.checks', first);
    case 'checks':
      return step('planPage.do.check', sentences(`${entryText(first, results, t)}.`, reprint), 'planPage.start.checks', first);
    case 'finding': {
      const found = holds.flatMap((entry) => (entry.kind === 'finding' ? [entryText(entry, results, t)] : []));
      return found.length === 1
        ? step('planPage.do.finding', reprint ?? '', 'planPage.start.finding', first, { finding: found[0]! })
        : step('planPage.do.findings', sentences(`${found.join(', ')}.`, reprint), 'planPage.start.finding', first, { count: String(found.length) });
    }
  }
  const print = (title: MessageKey, about: string, button: MessageKey = 'planPage.start.print') => step(title, about, button, 'print');
  switch (needOf(part)) {
    case 'reprint':
      return print('planPage.do.reprint', reprint ?? '');
    case 'print': {
      const failed = rowNote(part);
      if (failed === null) return print('planPage.do.print', madeFor(part));
      const note = wholePrints(part).find((p) => p.result === 'failed' && !p.outdated)?.note;
      return print('planPage.do.again', sentences(`${failed}.`, note));
    }
    case 'report': {
      if (part.fits_off.length > 0) return print('planPage.do.correct', `${rowNote(part)}.`, 'planPage.start.correct');
      // The checks go by the printer and the material of now, and the lifecycle of a printed part does not name what they find.
      if (printedElsewhere(part)) return print('planPage.do.again', sentences(rowNote(part), warned(part) && `${warned(part)}.`));
      const asked = wholePrints(part).find((p) => p.asks);
      const table = checks?.fits && fitOrigin(checks.fits.fit_source) === 'default' ? t('planPage.about.defaultFits') : null;
      return print('planPage.do.report', sentences(asked && t('planPage.about.printed', { when: printedOn(asked) }), table), 'planPage.start.report');
    }
    default:
      return part.lifecycle.status === 'checked'
        ? print('planPage.do.export', t('planPage.about.export'))
        : step('planPage.do.check', '', 'planPage.start.checks', { kind: 'stopped' });
  }
}

/** The step as one line, such as "Print Servo tray". */
export function stepTitle({ title, params }: PlanStep): string {
  return t(title, params);
}

/** What comes after the first entry: the others that nothing blocks, then the first ones that wait, each with what for. */
export function upcoming(plan: ProjectPlanView, count = 2): { item: PlanItemView; held: string | null }[] {
  const free = plan.next.slice(1).flatMap((id) => plan.items.find((item) => item.id === id) ?? []);
  const waiting = plan.items.filter((item) => !item.finished && item.waits_for.length + item.asks.length > 0);
  return [...free.map((item) => ({ item, held: null })), ...waiting.map((item) => ({ item, held: heldText(item, plan, t) }))].slice(0, count);
}

/** What the checks found that nobody accepted, such as "1 failure, 1 warning", or `null` for nothing. */
const warned = ({ lifecycle }: PartView): string | null => findingsLabel(lifecycle, t);

/** The printer and the material of a part, or an empty text without them. */
function madeFor(part: PartView): string {
  const target = part.made_for?.target;
  return target ? [target.printer.name, target.material.name].join(' · ') : '';
}

/** What the page says below a part's name. `due`: it waits for the user. */
export interface CardNote {
  text: string;
  due: boolean;
}

export function cardNote(one: PagePart, core: CoreState): CardNote | null {
  const { item, part } = one;
  const due = (text: string): CardNote => ({ text, due: true });
  const note = (text: string): CardNote => ({ text, due: false });
  if (one.status === 'planned') return plannedNote(one, core.plan);
  const life = part!.lifecycle;
  const change = core.pendingChange;
  const preview = change && [...change.meshes, ...change.parts].some((changed) => changed.part === one.id) ? t('planPage.card.preview') : null;
  const warnings = warned(part!);
  if (warnings || life.outdated) return due([life.outdated ? t('planPage.card.reprint') : null, warnings, preview].filter(Boolean).join(' · '));
  if (preview) return due(preview);
  switch (one.status) {
    case 'modeled': {
      const [first] = blockerEntries(life.next.blockers);
      if (!first) return null;
      const waits = first.kind === 'building' || first.kind === 'checks';
      return { text: t(CARD_BLOCKED[first.kind] ?? 'planPage.card.checks'), due: !waits };
    }
    case 'checked':
      return note(life.accepted > 0 ? t('lifecycle.accepted', { count: life.accepted }) : t('planPage.card.noWarnings'));
    case 'print_ready': {
      const failed = rowNote(part!);
      return failed ? due(failed) : note(madeFor(part!));
    }
    case 'printed':
      if (part!.fits_off.length > 0) return due(t('planPage.card.fitsOff'));
      return due(t(printedElsewhere(part!) ? 'planPage.card.printAgain' : 'prep.need.report'));
    case 'fit_confirmed': {
      const print = part!.prints.find((p) => p.confirmed);
      return print ? note(t('planPage.card.printed', { when: printedOn(print) })) : item?.note ? note(short(item.note)) : null;
    }
  }
}

const CARD_BLOCKED: Partial<Record<BlockerEntry['kind'], MessageKey>> = {
  building: 'planPage.card.building',
  stopped: 'planPage.card.stopped',
  target: 'planPage.card.target',
  checks: 'planPage.card.checks',
};

/** A part without a shape: what holds it, or what the plan says of it. */
function plannedNote({ item, part }: PagePart, plan: ProjectPlanView): CardNote | null {
  if (part?.lifecycle.failed) return { text: t('planPage.card.failed'), due: true };
  if (part?.lifecycle.next.blockers.some((blocker) => blocker.kind === 'building')) return { text: t('planPage.card.building'), due: false };
  const asked = item?.asks.flatMap((id) => plan.questions.find((q) => q.id === id)?.question ?? []) ?? [];
  if (asked.length > 0) return { text: short(asked.join(' ')), due: true };
  const needs = item?.waits_for.flatMap((id) => plan.items.find((other) => other.id === id)?.name ?? []) ?? [];
  if (needs.length > 0) return { text: t('projectPlan.waitsFor', { names: needs.join(', ') }), due: false };
  return item?.note ? { text: short(item.note), due: false } : null;
}

/** What the project is, in a line: its parts and tasks, its printer and material, and when it was open before. */
export function aboutProject(core: CoreState, parts: readonly PagePart[]): string {
  const target = core.project?.made_for?.target;
  const last = lastSession(core.recent.items, core.project?.folder);
  const tasks = core.plan.items.filter((item) => item.task);
  const done = tasks.filter((task) => task.done).length;
  return [
    parts.length === 1 ? t('planPage.part') : t('planPage.parts', { count: parts.length }),
    tasks.length === 0 ? null : t(tasks.length === 1 ? 'planPage.taskDone' : 'planPage.tasksDone', { count: done, total: tasks.length }),
    target?.printer.name,
    target?.material.name,
    last === '' ? null : t('planPage.lastSession', { when: last }),
  ]
    .filter(Boolean)
    .join(' · ');
}

/** When the project in `folder` was opened before, or an empty text for one opened the first time. */
function lastSession(items: readonly RecentItem[], folder: string | undefined): string {
  return usedAt(items.find((item) => item.folder === folder)?.opened_before ?? '');
}

/** What the assistant cost this month over every provider, or `null` until the core has added it up (F-305). */
export function monthCost({ month, providers }: CostsView): { cost_usd: number; unpriced_tokens: number } | null {
  if (month === null) return null;
  return {
    cost_usd: providers.reduce((sum, { month: total }) => sum + total.cost_usd, 0),
    unpriced_tokens: providers.reduce((sum, { month: total }) => sum + total.unpriced_tokens, 0),
  };
}
