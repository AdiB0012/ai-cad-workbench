// The Design tool bar above the model (spec section 7, "Modes"; F-101,
// F-902; docs/architecture.md, "Design tool bar"): its eight buttons as
// registered actions, so the palette lists them too (NF-20), and the tools
// each one offers. A button opens a form beside the view, which sends the
// same `edit_call` as the right-click menu and the AI (AC-23).
import type { Actions } from '../actions';
import type { CoreState } from '../core-state.svelte';
import type { MessageKey } from '../i18n/index.svelte';
import type { View } from '../view.svelte';
import type { EditMenu } from './edit-menu.svelte';

/** One thing a button makes: a tool, with the group of fields its form asks for where the tool takes one of several. */
export interface Way {
  tool: string;
  group: string | null;
  label: MessageKey;
}

/** The buttons, in the order of the mockup, with what each makes. */
export const DESIGN_TOOLS = {
  // Its form is ACW-104's, which draws the shapes a schema cannot ask for.
  sketch: [],
  extrude: [{ tool: 'add_extrude', group: null, label: 'tool.add_extrude' }],
  revolve: [{ tool: 'add_revolve', group: null, label: 'tool.add_revolve' }],
  loft: [{ tool: 'add_loft', group: null, label: 'tool.add_loft' }],
  fillet: [
    { tool: 'add_fillet', group: null, label: 'tool.add_fillet' },
    { tool: 'add_chamfer', group: null, label: 'tool.add_chamfer' },
  ],
  hole: [{ tool: 'add_hole', group: null, label: 'tool.add_hole' }],
  pattern: [
    { tool: 'add_pattern', group: 'linear', label: 'design.linear' },
    { tool: 'add_pattern', group: 'polar', label: 'design.polar' },
  ],
  mirror: [{ tool: 'add_mirror', group: null, label: 'tool.add_mirror' }],
} as const satisfies Record<string, readonly Way[]>;

export type DesignTool = keyof typeof DESIGN_TOOLS;

/** The buttons' ids, in order. */
export const DESIGN_BUTTONS = Object.keys(DESIGN_TOOLS) as DesignTool[];

/**
 * Why the core takes no hand edit now, or `null` when it does: a change
 * waits for Accept or Reject, or the assistant's turn holds the workspace
 * (AD-16).
 */
export function lockedBy(core: CoreState): MessageKey | null {
  if (core.pendingChange !== null || core.fixPreviewed) return 'design.waiting';
  return core.chat.turn === null ? null : 'design.busy';
}

/** Why the button `id` cannot be used now, or `null` when it can. */
export function whyNot(core: CoreState, id: DesignTool): MessageKey | null {
  if (DESIGN_TOOLS[id].length === 0) return 'design.sketchLater';
  if (core.parts.length === 0) return 'design.noPart';
  return lockedBy(core);
}

/**
 * Registers the buttons. A button opens its form, and closes it again. The
 * bar is Design's, so an action the palette runs in another mode goes there
 * first.
 */
export function registerDesignActions(actions: Actions, core: CoreState, view: View, menu: EditMenu): void {
  for (const id of DESIGN_BUTTONS) {
    const tools: readonly Way[] = DESIGN_TOOLS[id];
    const why = (): MessageKey | null => whyNot(core, id) ?? (menu.sending ? 'design.sending' : null);
    actions.register({
      id: `design.${id}`,
      label: () => `design.${id}`,
      title: () => `design.${id}.title`,
      enabled: () =>
        core.project !== null &&
        core.recovery === null &&
        why() === null &&
        tools.every(({ tool }) => core.tools.some((offered) => offered.name === tool)),
      why,
      pressed: () => menu.bar === id,
      run: () => {
        view.mode = 'design';
        // A click in the view picks for the form, so it no longer measures
        // or looks for the pieces of a joint.
        if (actions.has('viewport.select')) actions.run('viewport.select');
        menu.joint = null;
        menu.bar = menu.bar === id ? null : id;
      },
    });
  }
}
