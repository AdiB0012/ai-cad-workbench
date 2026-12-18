// Actions on the project: new, open, close, undo and redo, and the answer
// to a crash recovery. Each sends a command to the core and waits for its
// patch; none changes the window's state itself (F-107).
import type { Actions } from './actions';
import type { CoreState } from './core-state.svelte';
import { t } from './i18n/index.svelte';

/** Registers the project actions on `actions`. */
export function registerProjectActions(actions: Actions, state: CoreState): void {
  // While a recovery waits, nothing else happens to a project (F-115).
  const free = () => state.recovery === null;
  actions.register({
    id: 'project.new',
    label: () => 'project.new',
    title: () => 'project.new.title',
    shortcut: 'Ctrl+N',
    run: () => void state.pickAnd('project_create', t('project.pickNew')),
    enabled: free,
  });
  actions.register({
    id: 'project.open',
    label: () => 'project.open',
    title: () => 'project.open.title',
    shortcut: 'Ctrl+O',
    run: () => void state.pickAnd('project_open', t('project.pickOpen')),
    enabled: free,
  });
  actions.register({
    id: 'project.close',
    label: () => 'project.close',
    run: () => void state.run('project_close'),
    enabled: () => state.project !== null,
  });
  // Undo and redo go to the core's transaction manager (F-205).
  actions.register({
    id: 'edit.undo',
    label: () => 'action.undo',
    shortcut: 'Ctrl+Z',
    run: () => void state.undo(),
    enabled: () => state.project !== null && state.history.undo.length > 0,
  });
  actions.register({
    id: 'edit.redo',
    label: () => 'action.redo',
    shortcut: 'Ctrl+Shift+Z',
    run: () => void state.redo(),
    enabled: () => state.project !== null && state.history.redo.length > 0,
  });
  actions.register({
    id: 'recovery.restore',
    label: () => 'recovery.restore',
    run: () => void state.run('project_recover', { restore: true }),
    enabled: () => state.recovery !== null,
  });
  actions.register({
    id: 'recovery.discard',
    label: () => 'recovery.discard',
    run: () => void state.run('project_recover', { restore: false }),
    enabled: () => state.recovery?.can_discard ?? false,
  });
  actions.register({
    id: 'notice.dismiss',
    label: () => 'notice.dismiss',
    title: () => 'notice.dismiss.title',
    run: () => state.dismissFailure(),
    enabled: () => state.failure !== null,
  });
}
