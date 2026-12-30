// The next step of the part in view, as the bottom panel names it (F-906):
// "Next step: pass the print checks, blocked by Overhang 62°". The core
// derives the step and its blockers from the part's lifecycle facts
// (AD-14); the window only words them and links each blocker to its cause.
import type { Blocker, CheckName, CheckResult, LifecycleStatus, NextStep } from './core';
import { checkName, resultLabel } from './checks';
import type { MessageKey } from './i18n/index.svelte';
import { partName } from './names.svelte';

type Translate = (key: MessageKey, params?: Record<string, string | number>) => string;

/** What each step asks of the user; Planned is never a next step. */
const STEPS: Record<Exclude<LifecycleStatus, 'planned'>, MessageKey> = {
  modeled: 'next.step.modeled',
  checked: 'next.step.checked',
  print_ready: 'next.step.print_ready',
  printed: 'next.step.printed',
  fit_confirmed: 'next.step.fit_confirmed',
};

/**
 * One entry after "blocked by", by where its cause is: the fixes of a part
 * that does not rebuild, the target picker, a check's row in the issues
 * panel, the part's checks for a rebuild that stopped or for the checks
 * without a result, a print record, or a piece of a split part. A running rebuild has no place to
 * go: the user waits it out.
 */
export type BlockerEntry =
  | { kind: 'fixes' }
  | { kind: 'target' }
  | { kind: 'finding'; check: CheckName }
  | { kind: 'checks'; count: number; first: CheckName }
  | { kind: 'print'; print: number; failed: boolean }
  | { kind: 'building' }
  | { kind: 'stopped' }
  | { kind: 'piece'; part: string };

/**
 * The blockers as the bar lists them, in the core's order: each finding on
 * its own, since each has its own faces, and the checks without a result
 * as one entry where the first of them stands.
 */
export function blockerEntries(blockers: readonly Blocker[]): BlockerEntry[] {
  const entries: BlockerEntry[] = [];
  const seen = new Set<CheckName>();
  for (const blocker of blockers) {
    switch (blocker.kind) {
      case 'does_not_rebuild':
        entries.push({ kind: 'fixes' });
        break;
      case 'building':
        entries.push({ kind: 'building' });
        break;
      case 'rebuild_stopped':
        entries.push({ kind: 'stopped' });
        break;
      case 'no_target':
        entries.push({ kind: 'target' });
        break;
      case 'finding':
        // One row per check in the issues panel, so one entry per check.
        if (!seen.has(blocker.check)) entries.push({ kind: 'finding', check: blocker.check });
        seen.add(blocker.check);
        break;
      case 'unchecked': {
        const open = entries.find((e): e is Extract<BlockerEntry, { kind: 'checks' }> => e.kind === 'checks');
        if (open) open.count += 1;
        else entries.push({ kind: 'checks', count: 1, first: blocker.check });
        break;
      }
      case 'print_failed':
        entries.push({ kind: 'print', print: blocker.print, failed: true });
        break;
      case 'fit_unconfirmed':
        entries.push({ kind: 'print', print: blocker.print, failed: false });
        break;
      case 'piece':
        entries.push({ kind: 'piece', part: blocker.part });
        break;
    }
  }
  return entries;
}

/** The step, as "Next step: …" ends: what the user does next, or that the lifecycle is done. */
export function stepText(next: NextStep, t: Translate): string {
  return next.step === null || next.step === 'planned' ? t('next.done') : t(STEPS[next.step]);
}

/**
 * The words of one entry. A finding reads as its row in the issues panel
 * does, such as "Overhang 62°", from the part's result; without one, by the
 * check's name.
 */
export function entryText(entry: BlockerEntry, results: readonly CheckResult[], t: Translate): string {
  switch (entry.kind) {
    case 'fixes':
      return t('next.blocker.fixes');
    case 'building':
      return t('next.blocker.building');
    case 'stopped':
      return t('next.blocker.stopped');
    case 'target':
      return t('next.blocker.target');
    case 'finding': {
      const result = results.find((r) => r.check === entry.check);
      return result ? resultLabel(result) : checkName(entry.check);
    }
    case 'checks':
      return entry.count === 1 ? t('next.blocker.check', { check: checkName(entry.first) }) : t('next.blocker.checks', { count: entry.count });
    case 'print':
      return t(entry.failed ? 'next.blocker.printFailed' : 'next.blocker.fit');
    case 'piece':
      return partName(entry.part);
  }
}
