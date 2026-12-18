// Every toolbar button and menu item is a registered action, so the Ctrl+K
// command palette can list them all (NF-20). The palette itself follows
// with ACW-72; buttons render from this registry from the start.
import type { MessageKey } from './i18n/index.svelte';

export interface Action {
  /** A stable id, such as `view.toggleProject`. */
  id: string;
  /** The label, also used as the button's accessible name. */
  label: () => MessageKey;
  run: () => void;
  /** Whether the action can run now. Default: always. */
  enabled?: () => boolean;
  /** For toggles: whether the action's state is on. */
  pressed?: () => boolean;
}

export class Actions {
  private readonly byId = new Map<string, Action>();

  /** Adds an action and returns a function that removes it again. */
  register(action: Action): () => void {
    if (this.byId.has(action.id)) {
      throw new Error(`action ${action.id} is registered twice`);
    }
    this.byId.set(action.id, action);
    return () => {
      if (this.byId.get(action.id) === action) {
        this.byId.delete(action.id);
      }
    };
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

  /** Every registered action, sorted by id: what the palette will list. */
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
