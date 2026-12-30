// The Design tool bar above the model (spec section 7, "Modes"; F-101,
// F-902; docs/architecture.md, "Design tool bar"): its buttons as
// registered actions, so the palette lists them too (NF-20), and the tools
// each one offers. A button opens a form beside the view, which makes the
// same calls as the right-click menu and the AI (AC-23). "New part" is here
// too: the project tree asks for its name. So are the ready-made parts to
// start from, whose form stands in the same place (ACW-150).
import type { Actions } from '../actions';
import type { CoreState } from '../core-state.svelte';
import { t, type MessageKey } from '../i18n/index.svelte';
import { READY_PARTS, type ReadyPart } from '../ready';
import type { Placed } from '../swap';
import type { View } from '../view.svelte';
import type { BarForm, EditMenu } from './edit-menu.svelte';

/** One thing a button makes: a tool, with the group of fields its form asks for where the tool takes one of several. */
export interface Way {
  tool: string;
  group: string | null;
  label: MessageKey;
}

/** The buttons, in the order of the mockup and then the components, with what each makes. */
export const DESIGN_TOOLS = {
  // Its form is ShapeForm, as no schema can ask for a sketch's shapes.
  sketch: [
    { tool: 'add_sketch', group: null, label: 'shape.title' },
    { tool: 'add_extrude', group: null, label: 'shape.title' },
  ],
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
  // F-410: a gear by the pitch it is sold by or by its module, and how far apart two stand.
  gear: [
    { tool: 'add_gear', group: 'diametral_pitch', label: 'design.gearPitch' },
    { tool: 'add_gear', group: 'module_mm', label: 'design.gearModule' },
    { tool: 'gear_mesh', group: null, label: 'design.gearPair' },
  ],
  // F-400, F-404: what the user buys, from the component library.
  component: [{ tool: 'add_component', group: null, label: 'tool.add_component' }],
} as const satisfies Record<string, readonly Way[]>;

/** The buttons whose form asks for the values of the core's tools. */
export type FormTool = keyof typeof DESIGN_TOOLS;

/** `import` brings in a file, whose tools are the user's alone, so the core names none of them (F-700). */
export type DesignTool = FormTool | 'import';

/** The buttons' ids, in order. */
export const DESIGN_BUTTONS = [...(Object.keys(DESIGN_TOOLS) as FormTool[]), 'import'] as const satisfies readonly DesignTool[];

/**
 * Why the core takes no hand edit now, or `null` when it does: a change
 * waits for Accept or Reject, or the assistant's turn holds the workspace
 * (AD-16).
 */
export function lockedBy(core: CoreState): MessageKey | null {
  return core.waits ?? (core.chat.turn === null ? null : 'design.busy');
}

/** Why no button can be used now, or `null` when they can. */
export function whyNot(core: CoreState): MessageKey | null {
  if (core.parts.length === 0) return 'design.noPart';
  return lockedBy(core);
}

interface Window {
  actions: Actions;
  view: View;
  menu: EditMenu;
}

/** Opens the form of the ready-made part `id`, in place of any other (ACW-150). */
export function openReady(window: Window, id: ReadyPart): void {
  if (window.view.dialog === 'ready') window.view.closeDialog();
  window.menu.ready = id;
  openTool(window, 'ready');
}

/** Opens the form that builds a body over the imported model `feature` of `part` (F-704). */
export function openOver(window: Window, part: string, feature: string): void {
  window.menu.over = { part, feature };
  openTool(window, 'over');
}

/**
 * Opens the form that makes a mirror image of `of`, or changes the one that
 * `image` is (F-101). Where the original `stands` in a place, Assemble mode
 * shows the image on the other side of it.
 */
export function openMirror(window: Window, of: string, image: string | null, stands: boolean): void {
  window.menu.mirror = { of, image };
  window.view.layoutForm = null;
  openTool(window, 'mirrored', stands ? 'assemble' : 'design');
}

/** Opens the form that traces a line on `blueprint`, or the one that draws `line` anew (F-101). */
export function openTrace(window: Window, blueprint: string, line: { part: string; feature: string } | null = null): void {
  window.view.hiddenSheets.delete(blueprint);
  window.menu.trace = { blueprint, line };
  openTool(window, 'trace');
}

/** Opens the form that lays a body along the lines traced in `part` (F-101). */
export function openTraced(window: Window, part: string): void {
  window.menu.traced = part;
  openTool(window, 'traced');
}

/** Opens the form that moves the cuts of `part`, or cuts it for the first time (F-803). */
export function openCuts(window: Window, part: string): void {
  window.menu.cut = part;
  openTool(window, 'cuts');
}

/**
 * Opens the form that puts another component in the place of the one `at`
 * says (F-405). It stands beside Assemble too, where a component that is a
 * part of its own shows with what holds it.
 */
export function openSwap(window: Window, at: Placed, alone: boolean): void {
  window.menu.swap = at;
  window.view.layoutForm = null;
  openTool(window, 'swap', alone || window.view.mode === 'assemble' ? 'assemble' : 'design');
}

/**
 * Opens the form of the button `id`. The bar is Design's, so another `mode`
 * gives way to it. A click in the view picks for the form, so it no longer
 * measures or looks for the pieces of a joint.
 */
export function openTool({ actions, view, menu }: Window, id: BarForm, mode: 'design' | 'assemble' = 'design'): void {
  view.mode = mode;
  view.planOpen = false;
  if (actions.has('viewport.select')) actions.run('viewport.select');
  menu.joint = null;
  menu.bar = id;
  menu.opened += 1;
}

/**
 * Registers the buttons, "New part" and the ready-made parts. A button
 * opens its form, and closes it again.
 */
export function registerDesignActions(actions: Actions, core: CoreState, view: View, menu: EditMenu): void {
  for (const id of DESIGN_BUTTONS) {
    const tools: readonly Way[] = id === 'import' ? [] : DESIGN_TOOLS[id];
    // A file may be the first thing in a project.
    const why = (): MessageKey | null => (id === 'import' ? lockedBy(core) : whyNot(core)) ?? (menu.sending ? 'design.sending' : null);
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
      run: () => (menu.bar === id ? (menu.bar = null) : openTool({ actions, view, menu }, id)),
    });
  }
  // They need no part, only a core that takes an edit.
  const canStart = (tool: string) =>
    core.project !== null &&
    core.recovery === null &&
    lockedBy(core) === null &&
    !menu.sending &&
    core.tools.some((offered) => offered.name === tool);
  const whyNoStart = (): MessageKey | null => lockedBy(core) ?? (menu.sending ? 'design.sending' : null);
  actions.register({
    id: 'part.new',
    label: () => 'part.new',
    title: () => 'part.newTitle',
    enabled: () => canStart('create_part'),
    why: whyNoStart,
    pressed: () => menu.naming,
    run: () => {
      menu.naming = !menu.naming;
      if (menu.naming) view.showTree('parts');
    },
  });
  actions.register({
    id: 'part.ready',
    label: () => 'ready.open',
    title: () => 'ready.openTitle',
    enabled: () => canStart('add_ready_part'),
    why: whyNoStart,
    run: () => (view.dialog = 'ready'),
  });
  for (const id of READY_PARTS) {
    actions.register({
      id: `ready.${id}`,
      label: () => 'ready.start',
      params: () => ({ part: t(`ready.${id}`) }),
      enabled: () => canStart('add_ready_part'),
      why: whyNoStart,
      run: () => openReady({ actions, view, menu }, id),
    });
  }
}
