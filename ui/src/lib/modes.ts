import type { MessageKey } from './i18n/index.svelte';

export type ModeId = 'design' | 'assemble' | 'print' | 'analyze';

export interface Mode {
  id: ModeId;
  label: MessageKey;
  /** The release that brings the mode (docs/architecture.md, "Layout, modes and languages"). */
  release: number;
}

/** Every mode, in the order of the part lifecycle (spec section 7, "Modes"). */
export const MODES: readonly Mode[] = [
  { id: 'design', label: 'mode.design', release: 1 },
  { id: 'assemble', label: 'mode.assemble', release: 2 },
  { id: 'print', label: 'mode.print', release: 1 },
  { id: 'analyze', label: 'mode.analyze', release: 3 },
];

/** The release this build belongs to. */
export const RELEASE = 1;

/** The modes this build shows: Design and Print prep in R1. */
export function availableModes(release: number = RELEASE): Mode[] {
  return MODES.filter((mode) => mode.release <= release);
}
