// The window's key handler: a shortcut runs its registered action (spec
// section 7, key interactions).
import type { Actions } from './actions';
import { belongsToTextField, shortcutOf, type KeyPress } from './shortcuts';
import type { View } from './view.svelte';

/** Where a key press lands: whether the focus is in a field that takes text. */
export interface KeyTarget {
  inTextField: boolean;
}

/** Whether `target` takes typed text: a text input, a text area or editable content. */
export function isTextField(target: EventTarget | null): boolean {
  if (typeof HTMLElement === 'undefined' || !(target instanceof HTMLElement)) {
    return false;
  }
  if (target.isContentEditable || target instanceof HTMLTextAreaElement || target instanceof HTMLSelectElement) {
    return true;
  }
  if (target instanceof HTMLInputElement) {
    return !['button', 'checkbox', 'radio', 'range', 'reset', 'submit', 'color', 'file', 'image'].includes(
      target.type,
    );
  }
  return false;
}

/**
 * Whether the press is the webview's own "select all" outside a field, which
 * marks every text of the window. The app has no such thing to select.
 */
export function marksThePage(press: KeyPress, inTextField: boolean): boolean {
  return !inTextField && (press.ctrlKey || press.metaKey) && !press.altKey && press.key.toLowerCase() === 'a';
}

/**
 * Whether the webview's own right-click menu on `target` is the one of the
 * page, which offers Back, Reload and Print. A text field, selected text and
 * a picture have menus of their own, such as to copy and paste.
 */
export function offersReload(target: EventTarget | null, selection: Selection | null): boolean {
  if (isTextField(target) || target instanceof HTMLImageElement) {
    return false;
  }
  return !(selection && !selection.isCollapsed && target instanceof Node && selection.containsNode(target, true));
}

/**
 * Runs the action that `press` is the shortcut of. Returns whether the key
 * press was used, so the caller can stop the webview's own handling.
 *
 * - In a text field, the keys that edit text stay with the field.
 * - While a dialog is open, the window behind it takes no shortcuts. Only
 *   the palette's own shortcut still works, to close it again.
 * - While the project's plan shows, the view and its parts are out of sight,
 *   so their keys, which have no Ctrl, do nothing (F-901).
 * - A disabled action uses the press too: Ctrl+Z with nothing to undo must
 *   not fall through to the webview. An action may let its press through
 *   while disabled, as Escape with nothing to clear does.
 * - A key that acts on what is picked waits for `picking`, a click the core
 *   has not answered yet: it means the part clicked, not the one before.
 */
export function runShortcut(press: KeyPress, target: KeyTarget, actions: Actions, view: View, picking: Promise<unknown> | null = null): boolean {
  const shortcut = shortcutOf(press);
  if (shortcut === null) {
    return false;
  }
  const action = actions.forShortcut(shortcut);
  if (!action) {
    return false;
  }
  if (target.inTextField && belongsToTextField(shortcut)) {
    return false;
  }
  if (view.problem || (view.dialog !== null && !(view.dialog === 'palette' && action.id === 'palette.toggle'))) {
    return false;
  }
  if (view.planOpen && !shortcut.startsWith('Ctrl+')) {
    return false;
  }
  if (action.passWhenDisabled && !actions.isEnabled(action.id)) {
    return false;
  }
  if (action.onPicked && picking) {
    void picking.then(() => actions.has(action.id) && actions.run(action.id));
  } else {
    actions.run(action.id);
  }
  return true;
}
