// Which parts the viewport shows (F-109): the eye of each part in the
// project tree, "Show only this part" and "Show all parts". What is hidden
// belongs to the window (AD-01): nothing here reaches the core, so it makes
// no undo step and no new version of a part. Every way to it is a
// registered action, so the palette lists it (NF-20).
import { tick } from 'svelte';
import type { Actions } from './actions';
import type { CoreState } from './core-state.svelte';
import type { View } from './view.svelte';
import { partName } from './names.svelte';
import { withPieces } from './pieces';

/** What the right-click menu offers for the parts of the selection, by the ids of their actions. */
export const PART_VIEW_ENTRIES = ['parts.only', 'parts.hide'];

/** The parts the menu and the keys act on: those of the selection, else the picked feature's. */
export function pickedParts(core: CoreState): string[] {
  const selected = [...new Set(core.selectedRefs.map((s) => s.part))];
  return selected.length > 0 ? selected : core.selection ? [core.selection.part] : [];
}

/** Those parts, each with the pieces it prints in: they are hidden and shown together (F-803). */
const pickedWhole = (core: CoreState): string[] => [...new Set(pickedParts(core).flatMap((part) => withPieces(core.parts, part)))];

/** Why no part can be hidden now: Print prep shows the one on the plate alone. */
const onPlate = (view: View) => (view.mode === 'print' ? ('parts.onePlate' as const) : null);

/** Fits the view to what it shows, once the viewport has drawn the change. */
function fit(actions: Actions): void {
  void tick().then(() => actions.has('viewport.fit') && actions.run('viewport.fit'));
}

/** Shows only `parts`, or every part again when nothing else shows already, and fits the view to them. */
function toggleOnly(actions: Actions, core: CoreState, view: View, parts: string[]): void {
  const all = core.parts.map((part) => part.id);
  if (view.showsOnly(parts, all)) view.hidden.clear();
  else view.showOnly(parts, all);
  fit(actions);
}

/** Registers what acts on the selected parts, and the way back to every part. */
export function registerVisibilityActions(actions: Actions, core: CoreState, view: View): void {
  const all = () => core.parts.map((part) => part.id);
  const several = () => pickedParts(core).length > 1;
  /** Whether each picked part is hidden, so the key shows them again. */
  const away = () => pickedWhole(core).every((id) => view.hidden.has(id));
  actions.register({
    id: 'parts.only',
    label: () => (several() ? 'parts.onlyThese' : 'parts.only'),
    title: () => 'parts.onlyTitle',
    shortcut: 'I',
    onPicked: true,
    enabled: () => !onPlate(view) && pickedParts(core).length > 0 && core.parts.length > 1,
    why: () => onPlate(view),
    pressed: () => view.showsOnly(pickedWhole(core), all()),
    run: () => toggleOnly(actions, core, view, pickedWhole(core)),
  });
  actions.register({
    id: 'parts.hide',
    label: () => {
      if (pickedParts(core).length > 0 && away()) return several() ? 'parts.showThese' : 'parts.show';
      return several() ? 'parts.hideThese' : 'parts.hide';
    },
    title: () => 'parts.hideTitle',
    shortcut: 'H',
    onPicked: true,
    enabled: () => !onPlate(view) && pickedParts(core).length > 0,
    why: () => onPlate(view),
    run: () => view.setHidden(pickedWhole(core), !away()),
  });
  actions.register({
    id: 'parts.showAll',
    label: () => 'parts.showAll',
    title: () => 'parts.showAllTitle',
    shortcut: 'Shift+H',
    enabled: () => !onPlate(view) && view.hidden.size > 0,
    why: () => onPlate(view),
    run: () => {
      view.hidden.clear();
      fit(actions);
    },
  });
}

/** Registers the eye of `part` and its "Show only", and returns what takes them out again. */
export function registerPartVisibility(actions: Actions, core: CoreState, view: View, part: string): () => void {
  const whole = () => withPieces(core.parts, part);
  const removes = [
    actions.register({
      id: `part.eye.${part}`,
      label: () => (view.hidden.has(part) ? 'part.show' : 'part.hide'),
      params: () => ({ part: partName(part) }),
      enabled: () => !onPlate(view),
      why: () => onPlate(view),
      run: () => view.setHidden(whole(), !view.hidden.has(part)),
    }),
    actions.register({
      id: `part.only.${part}`,
      label: () => 'part.only',
      title: () => 'part.onlyTitle',
      params: () => ({ part: partName(part) }),
      enabled: () => !onPlate(view) && core.parts.length > 1,
      why: () => onPlate(view),
      pressed: () => view.showsOnly(whole(), core.parts.map((p) => p.id)),
      run: () => {
        const of = core.parts.find((p) => p.id === part)?.piece?.of;
        if (of !== undefined) view.inPieces.add(of);
        toggleOnly(actions, core, view, whole());
      },
    }),
  ];
  return () => removes.forEach((remove) => remove());
}

/**
 * The parts the assistant's work points at, which show again when it
 * arrives (F-109): those a plan that waits for approval names in its
 * checks, and those a change that waits for Accept or Reject alters or
 * moves.
 */
export function partsPointedAt(core: CoreState): string[] {
  const plan = core.chat.plans.find((p) => p.state === 'proposed');
  const change = core.pendingChange;
  return [
    ...new Set([
      ...(plan?.proposed.assertions.flatMap((a) => (a.part === undefined ? [] : [a.part])) ?? []),
      ...(change?.parts.map((p) => p.part) ?? []),
      ...(change?.meshes.map((m) => m.part) ?? []),
      ...(change?.places.map((p) => p.part) ?? []),
    ]),
  ].sort();
}
