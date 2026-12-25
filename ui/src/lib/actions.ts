// Every toolbar button and menu item is a registered action, so the Ctrl+K
// command palette can list them all (NF-20) and a keyboard shortcut can run
// any of them.
import type { MessageKey } from './i18n/index.svelte';
import { isShortcut } from './shortcuts';

export interface Action {
  /** A stable id, such as `view.toggleProject`. */
  id: string;
  /** The label, also used as the button's accessible name. */
  label: () => MessageKey;
  /**
   * What the action does, for the command palette and the button's tooltip,
   * where a short label such as "Checks" would be unclear. Default: `label`.
   */
  title?: () => MessageKey;
  /** The keyboard shortcut, such as `Ctrl+K` (see `shortcuts.ts`). */
  shortcut?: string;
  /** A second shortcut that does the same, for who knows that one: the window shows only the first. */
  alsoShortcut?: string;
  /** Whether the command palette lists the action. Default: true. */
  palette?: boolean;
  run: () => void;
  /** Whether the action can run now. Default: always. */
  enabled?: () => boolean;
  /** Why the action cannot run now, for its button's tooltip: `title` does not say it. */
  why?: () => MessageKey | null;
  /** For toggles: whether the action's state is on. */
  pressed?: () => boolean;
  /** Values for the label's and title's `{name}` places, such as a part's id. */
  params?: () => Record<string, string>;
  /**
   * Whether a press of the shortcut goes on to the webview while the
   * action is disabled. Default: false, so Ctrl+Z with nothing to undo
   * does not reach it; Escape with nothing to clear may.
   */
  passWhenDisabled?: boolean;
  /** Whether the action acts on what is picked, so its key waits for a click the core still works on. */
  onPicked?: boolean;
}

export class Actions {
  private readonly byId = new Map<string, Action>();
  private readonly byShortcut = new Map<string, Action>();

  /** Adds an action and returns a function that removes it again. */
  register(action: Action): () => void {
    if (this.byId.has(action.id)) {
      throw new Error(`action ${action.id} is registered twice`);
    }
    const shortcuts = [action.shortcut, action.alsoShortcut].filter((s) => s !== undefined);
    for (const shortcut of shortcuts) {
      if (!isShortcut(shortcut)) {
        throw new Error(`action ${action.id} has a malformed shortcut ${shortcut}`);
      }
      const taken = this.byShortcut.get(shortcut);
      if (taken) {
        throw new Error(`actions ${taken.id} and ${action.id} share the shortcut ${shortcut}`);
      }
    }
    for (const shortcut of shortcuts) this.byShortcut.set(shortcut, action);
    this.byId.set(action.id, action);
    return () => {
      if (this.byId.get(action.id) === action) {
        this.byId.delete(action.id);
      }
      for (const shortcut of shortcuts) {
        if (this.byShortcut.get(shortcut) === action) this.byShortcut.delete(shortcut);
      }
    };
  }

  /** The action that `shortcut` runs, if any. */
  forShortcut(shortcut: string): Action | undefined {
    return this.byShortcut.get(shortcut);
  }

  /** The action with this id. A button for an unknown action is a bug. */
  get(id: string): Action {
    const action = this.byId.get(id);
    if (!action) {
      throw new Error(`no action ${id}`);
    }
    return action;
  }

  has(id: string): boolean {
    return this.byId.has(id);
  }

  /** Every registered action, sorted by id. */
  all(): Action[] {
    return [...this.byId.values()].sort((a, b) => a.id.localeCompare(b.id));
  }

  isEnabled(id: string): boolean {
    return this.get(id).enabled?.() ?? true;
  }

  /** Runs the action if it is enabled. Returns whether it ran. */
  run(id: string): boolean {
    const action = this.get(id);
    if (!(action.enabled?.() ?? true)) {
      return false;
    }
    action.run();
    return true;
  }
}
