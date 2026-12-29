// The right-click menu's entries as registered actions, so the palette lists
// the same ones for the current selection (F-120, NF-20). An entry that
// changes the model sends `edit_call` with a tool a model may call too
// (F-902); one that only reads sends `read_call`.
import { tick } from 'svelte';
import type { Action, Actions } from '../actions';
import type { CoreState } from '../core-state.svelte';
import { isMessageKey, t } from '../i18n/index.svelte';
import { fullName, partName } from '../names.svelte';
import { openPart } from '../project-tree';
import type { View } from '../view.svelte';
import type { EditMenu } from './edit-menu.svelte';
import { lockedBy, openTool } from './design-bar';
import { formsFor, rankOf, takesReferences, targetOf } from './forms';
import { offersJoints, startOf } from '../joints/pieces';
import type { FieldKind } from './schema';

/** What the entries act on. */
export interface MenuContext {
  actions: Actions;
  core: CoreState;
  view: View;
  menu: EditMenu;
}

/** The menu's name for a tool, or its own name in words when the app has none for it. */
export function toolName(tool: string): string {
  const key: string = `tool.${tool}`;
  return isMessageKey(key) ? t(key) : tool.replaceAll('_', ' ').replace(/^add /, '');
}

/** The entries for a feature, by the ids of their actions. */
export const FEATURE_ENTRIES = ['feature.edit', 'rename', 'feature.suppress', 'feature.delete'];

/** Registers the entries for the picked feature: edit and delete. `feature.suppress` is a project action, and `rename` is one for parts too. */
export function registerFeatureEntries({ actions, core, view }: MenuContext): () => void {
  const picked = () => (core.recovery === null ? core.selection : null);
  const offers = (tool: string) => core.tools.some((offered) => offered.name === tool);
  const removes = [
    actions.register({
      id: 'feature.edit',
      label: () => 'feature.edit',
      title: () => 'feature.edit.title',
      enabled: () => picked() !== null,
      run: () => {
        const sel = picked();
        if (!sel) return;
        // The fields show with the open part's features.
        openPart(core, view, sel.part);
        view.showTree('features');
        // Once the panel shows, and the menu or palette has given its focus back.
        void tick().then(() => actions.has('properties.focus') && actions.run('properties.focus'));
      },
    }),
    actions.register({
      id: 'feature.delete',
      label: () => 'feature.delete',
      title: () => 'feature.delete.title',
      enabled: () => picked() !== null && offers('delete_feature'),
      run: () => {
        const sel = picked();
        if (sel) {
          const label = t('edit.delete', { feature: fullName(sel.part, sel.feature.id) });
          void core.edit('delete_feature', { part: sel.part, id: sel.feature.id }, label);
        }
      },
    }),
  ];
  return () => removes.forEach((remove) => remove());
}

/** An entry of the selection's menu. Each group stands apart from the one before. */
export interface Entry {
  group: 'tools' | 'ask' | 'delete';
  action: Action;
}

/** What can be done to a part that follows another one: what it has for itself (F-101). */
const OF_AN_IMAGE = ['set_orientation'];

/** The entries for the current selection: empty when nothing is selected. */
export function selectionEntries({ actions, core, view, menu }: MenuContext): Entry[] {
  const selection = core.selectedRefs;
  const [first] = selection;
  if (!first || core.recovery) {
    return [];
  }
  // The features of a mirrored part are its original's, so its menu leads there (F-101).
  const original = core.parts.find((part) => part.id === first.part)?.follows ?? null;
  const target = targetOf(selection, core.meshes);
  // A face can take a side of an interface only once the project has one (F-118).
  const offeredHere = original === null ? core.tools : core.tools.filter(({ name }) => OF_AN_IMAGE.includes(name));
  const forms = formsFor(core.interfaces.length > 0 ? offeredHere : offeredHere.filter(({ name }) => name !== 'apply_interface'), target);
  const entries: Entry[] = forms.map((form) => ({
    group: 'tools',
    action: {
      id: `selection.${form.tool.name}`,
      label: () => 'menu.tool',
      title: () => 'menu.toolTitle',
      params: () => ({ tool: toolName(form.tool.name) }),
      enabled: () => !menu.sending,
      why: () => (menu.sending ? 'design.sending' : null),
      run: () => {
        // One form at a time: this one has the selection already.
        menu.bar = null;
        menu.form = form;
        view.dialog = 'tool';
      },
    },
  }));
  // A joint works on two pieces, so it has a picker of its own (F-507).
  const joint = original === null && offersJoints(core.tools) ? startOf(selection, core.meshes, (piece) => menu.flat?.(piece) ?? true) : null;
  if (joint) {
    entries.splice(forms.filter((form) => rankOf(form.tool.name) < rankOf('add_joint')).length, 0, {
      group: 'tools',
      action: {
        id: 'selection.add_joint',
        label: () => 'menu.joint',
        title: () => 'menu.jointTitle',
        enabled: () => !menu.sending,
        why: () => (menu.sending ? 'design.sending' : null),
        run: () => menu.join(view, joint),
      },
    });
  }
  const offered = (name: string) => core.tools.find((tool) => tool.name === name);
  const face = first.reference && 'face' in first.reference ? first.reference.face : null;
  // A shape lies on a flat face, or on a base plane of the part. Its form
  // stays open beside the view (F-107).
  const flat = face !== null && target?.body != null && (menu.flat?.({ part: first.part, face }) ?? true);
  if (original === null && selection.length === 1 && (flat || first.kind === 'part') && offered('add_sketch') && offered('add_extrude')) {
    const why = () => (menu.sending ? 'design.sending' : lockedBy(core));
    entries.unshift({
      group: 'tools',
      action: {
        id: 'selection.add_shape',
        label: () => 'menu.shape',
        title: () => (face === null ? 'menu.shapePartTitle' : 'menu.shapeFaceTitle'),
        enabled: () => why() === null,
        why,
        run: () => openTool({ actions, view, menu }, 'sketch'),
      },
    });
  }
  // `place_part` takes more than a short form asks, so it has a form of its
  // own in Assemble mode (F-111).
  if (selection.length === 1 && (face !== null || first.kind === 'part') && offered('place_part')) {
    entries.push({
      group: 'tools',
      action: {
        id: 'selection.place_part',
        label: () => (face === null ? 'menu.placePart' : 'menu.placeFace'),
        title: () => 'menu.placeTitle',
        run: () => view.openLayout({ kind: 'place', place: null, part: first.part, face }),
      },
    });
  }
  if (target && takesReferences(offered('measure'), target)) {
    entries.push({
      group: 'ask',
      action: {
        id: 'selection.measure',
        label: () => 'menu.measure',
        title: () => 'menu.measureTitle',
        run: () => {
          // The selection's panel shows the result; it hides while measuring by clicks.
          if (actions.has('viewport.select')) actions.run('viewport.select');
          void menu.measure(core, target);
        },
      },
    });
  }
  entries.push({
    group: 'ask',
    action: {
      id: 'selection.ask',
      label: () => 'menu.ask',
      title: () => 'menu.askTitle',
      run: () => {
        view.showAssistant();
        void tick().then(() => actions.has('chat.focus') && actions.run('chat.focus'));
      },
    },
  });
  if (selection.length === 1 && first.kind === 'part' && offered('delete_part')) {
    entries.push({
      group: 'delete',
      action: {
        id: 'selection.delete_part',
        label: () => 'menu.deletePart',
        title: () => 'menu.deletePartTitle',
        params: () => ({ part: partName(first.part) }),
        run: () => {
          const features = core.parts.find((part) => part.id === first.part)?.features.length ?? 0;
          menu.question = {
            tool: 'delete_part',
            input: { part: first.part },
            label: t('edit.deletePart', { part: partName(first.part) }),
            title: t('confirm.deletePart', { part: partName(first.part) }),
            text: original === null ? t('confirm.deletePartText', { count: features }) : t('confirm.deleteImageText', { of: partName(original) }),
            yes: 'confirm.delete',
          };
          view.dialog = 'confirm';
        },
      },
    });
  }
  return entries;
}

/** What to pick in the view for a field that takes a face or an edge. */
export function pickHint(kind: Extract<FieldKind, { kind: 'pick' | 'base' }>): string {
  if (kind.kind === 'pick' && kind.many) return t(kind.takes === 'edge' ? 'form.pickEdges' : 'form.pickFaces');
  return t(kind.takes === 'edge' ? 'form.pickEdge' : 'form.pickFace');
}

/** The name of a field in a tool's form, or its own name when the app has none for it. One inside a group, such as `linear.count`, goes by its last word unless its path has a name. */
export function fieldName(field: string): string {
  const last = field.split('.').at(-1)!;
  const key = [`field.${field}`, `field.${last}`].find(isMessageKey);
  return key === undefined ? last : t(key);
}

/**
 * A word a choice offers, such as `heat_insert`, as the form shows it. A word
 * that means something else in `field` has a name of its own there: X is a
 * direction for an axis, and the main load runs along it.
 */
export function optionName(word: string, field = ''): string {
  const key = [`option.${field}.${word}`, `option.${word}`].find(isMessageKey);
  return key === undefined ? word : t(key);
}
