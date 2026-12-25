// What the project tree says beside each part: its lifecycle status, with
// what holds it (F-900). The core derives the status (AD-14); the window
// only words it, in the user's language (NF-19).
import type { Lifecycle, LifecycleStatus, Standing } from './core/types';
import type { MessageKey } from './i18n/index.svelte';

type Translate = (key: MessageKey, params?: Record<string, string | number>) => string;

const NAMES: Record<LifecycleStatus, MessageKey> = {
  planned: 'lifecycle.planned',
  modeled: 'lifecycle.modeled',
  checked: 'lifecycle.checked',
  print_ready: 'lifecycle.print_ready',
  printed: 'lifecycle.printed',
  fit_confirmed: 'lifecycle.fit_confirmed',
};

const MEANINGS: Record<LifecycleStatus, MessageKey> = {
  planned: 'lifecycle.planned.title',
  modeled: 'lifecycle.modeled.title',
  checked: 'lifecycle.checked.title',
  print_ready: 'lifecycle.print_ready.title',
  printed: 'lifecycle.printed.title',
  fit_confirmed: 'lifecycle.fit_confirmed.title',
};

/** What the checks found that holds a part, with failures and warnings counted apart, such as "1 failure, 2 warnings"; `null` for nothing. */
export function findingsLabel({ failures, warnings }: Pick<Standing, 'failures' | 'warnings'>, t: Translate): string | null {
  const parts: string[] = [];
  if (failures > 0) parts.push(failures === 1 ? t('lifecycle.failure') : t('lifecycle.failures', { count: failures }));
  if (warnings > 0) parts.push(warnings === 1 ? t('lifecycle.warning') : t('lifecycle.warnings', { count: warnings }));
  return parts.length > 0 ? parts.join(', ') : null;
}

/** The status and its notes, as the mockup words them: "Modeled · 1 warning". */
export function lifecycleLabel(life: Standing, t: Translate): string {
  const parts = [t(NAMES[life.status])];
  if (life.failed) parts.push(t('lifecycle.failed'));
  const findings = findingsLabel(life, t);
  if (findings) parts.push(findings);
  if (life.accepted > 0) parts.push(t('lifecycle.accepted', { count: life.accepted }));
  if (life.outdated) parts.push(t('lifecycle.outdated'));
  return parts.join(' · ');
}

/** As many characters as a line of the status holds: "Modelliert · 1 Warnung". */
const LINE = 22;

/**
 * The status as the project tree shows it, whole, with a line for each part
 * of it that has no room beside the one before. The text alone decides
 * where a line ends, so a wider font never makes one row higher than the
 * next.
 */
export function lifecycleLines(life: Standing, t: Translate): string {
  const lines: string[] = [];
  for (const part of lifecycleLabel(life, t).split(' · ')) {
    const last = lines.at(-1);
    if (last !== undefined && `${last} · ${part}`.length <= LINE) lines[lines.length - 1] = `${last} · ${part}`;
    else lines.push(part);
  }
  // A count stays with what it counts, also where a narrow panel breaks a line.
  return lines.join(' ·\n').replace(/(\d) /g, '$1\u00a0');
}

/** What the status means, and what each note says, for the tooltip. */
export function lifecycleTitle(life: Lifecycle, t: Translate): string {
  const lines = [t(life.failed ? 'lifecycle.failed.title' : MEANINGS[life.status])];
  // A finding holds a part at Modeled; a print the user recorded stands over it (AD-17).
  if (life.failures + life.warnings > 0) lines.push(t(life.status === 'modeled' ? 'lifecycle.warnings.title' : 'lifecycle.warnings.printed.title'));
  if (life.accepted > 0) lines.push(t('lifecycle.accepted.title'));
  if (life.outdated) lines.push(t('lifecycle.outdated.title'));
  return lines.join(' ');
}
