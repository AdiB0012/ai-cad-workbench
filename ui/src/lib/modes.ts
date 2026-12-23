import type { MessageKey } from './i18n/index.svelte';

export type ModeId = 'design' | 'assemble' | 'print' | 'analyze';

export interface Mode {
  id: ModeId;
  label: MessageKey;
  /** What switching to the mode says in the command palette. */
  title: MessageKey;
  /** Whether the app has the mode yet (docs/architecture.md, "Layout, modes and languages"). */
  built: boolean;
}

/** Every mode, in the order of the part lifecycle (spec section 7, "Modes"). */
export const MODES: readonly Mode[] = [
  { id: 'design', label: 'mode.design', title: 'mode.design.switch', built: true },
  { id: 'assemble', label: 'mode.assemble', title: 'mode.assemble.switch', built: true },
  { id: 'print', label: 'mode.print', title: 'mode.print.switch', built: true },
  { id: 'analyze', label: 'mode.analyze', title: 'mode.analyze.switch', built: false },
];

/** The modes the window shows a tab for. */
export function availableModes(): Mode[] {
  return MODES.filter((mode) => mode.built);
}
