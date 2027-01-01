// The tools of the four bars above the model, one bar for each mode (spec
// section 7, "Modes"; docs/architecture.md, "Tool bars"). Each has an icon
// (`tool-icons.ts`), a picture of what it does (`tool-pictures.ts`) and a
// sentence (`bar.<tool>` in the message files). They are records over
// `BarTool`, so a new tool does not compile without all three.
import type { MessageKey } from './i18n/index.svelte';
import { DESIGN_BUTTONS } from './menu/design-bar';
import type { ModeId } from './modes';

/** The tools of each mode's bar, in their order. */
export const BAR_TOOLS = {
  design: DESIGN_BUTTONS,
  assemble: ['place', 'joint', 'interface', 'skeleton', 'guides', 'interference', 'explode'],
  print: ['optimize', 'orient', 'split', 'plate', 'export', 'open', 'print', 'mark', 'report'],
  analyze: ['mass', 'centre', 'balance', 'strength', 'overhang', 'compare'],
} as const satisfies Record<ModeId, readonly string[]>;

export type BarTool = (typeof BAR_TOOLS)[ModeId][number];

/** One button of a bar. */
export interface BarButton {
  tool: BarTool;
  /** The registered action it runs. */
  action: string;
  /** Its name, where the action's own is too long for the bar. */
  name?: string;
}

/** What `tool` does, in one plain sentence. */
export const toolSentence = (tool: BarTool): MessageKey => `bar.${tool}`;
