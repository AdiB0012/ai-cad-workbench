import { describe, expect, it } from 'vitest';
import { Actions } from './actions';
import { createMockCore } from './core/mock';
import { CoreState } from './core-state.svelte';
import { runShortcut } from './keyboard';
import { registerProjectActions } from './project-actions';
import { registerShellActions } from './shell-actions';
import type { KeyPress } from './shortcuts';
import { View } from './view.svelte';

function press(key: string, mods: Partial<Omit<KeyPress, 'key'>> = {}): KeyPress {
  return { key, code: '', ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, ...mods };
}

const ctrl = { ctrlKey: true };
const window = { inTextField: false };
const field = { inTextField: true };

function shell(): { actions: Actions; view: View } {
  const actions = new Actions();
  const view = new View();
  registerShellActions(actions, view);
  registerProjectActions(actions, new CoreState(createMockCore()), view);
  return { actions, view };
}

describe('window shortcuts', () => {
  it('run their action', () => {
    const { actions, view } = shell();
    expect(runShortcut(press('b', ctrl), window, actions, view)).toBe(true);
    expect(view.panels.project).toBe('hidden');
    expect(runShortcut(press('3', ctrl), window, actions, view)).toBe(true);
    expect(view.mode).toBe('print');
    expect(runShortcut(press(',', ctrl), window, actions, view)).toBe(true);
    expect(view.dialog).toBe('settings');
  });

  it('leave unknown keys to the webview', () => {
    const { actions, view } = shell();
    expect(runShortcut(press('q', ctrl), window, actions, view)).toBe(false);
    expect(runShortcut(press('Shift', { shiftKey: true }), window, actions, view)).toBe(false);
  });

  it('use the press of a disabled action, so it does not reach the webview', () => {
    const { actions, view } = shell();
    expect(actions.isEnabled('edit.undo')).toBe(false);
    expect(runShortcut(press('z', ctrl), window, actions, view)).toBe(true);
  });

  it('leave the hidden model alone while the plan shows, but not the window (F-901)', () => {
    const { actions, view } = shell();
    let fitted = 0;
    actions.register({ id: 'test.letter', label: () => 'viewport.fit', shortcut: 'F', run: () => fitted++ });
    view.openPlan();
    expect(runShortcut(press('f'), window, actions, view)).toBe(false);
    expect(fitted).toBe(0);
    expect(runShortcut(press('k', ctrl), window, actions, view)).toBe(true);
    expect(view.dialog).toBe('palette');
    view.dialog = null;
    // A mode is in the workspace, and so is every key once that shows.
    expect(runShortcut(press('1', ctrl), window, actions, view)).toBe(true);
    expect(view.planOpen).toBe(false);
    expect(runShortcut(press('f'), window, actions, view)).toBe(true);
    expect(fitted).toBe(1);
  });

  it('leave text editing keys to a text field, but not window keys', () => {
    const { actions, view } = shell();
    let undone = 0;
    actions.register({ id: 'test.letter', label: () => 'viewport.fit', shortcut: 'F', run: () => undone++ });
    expect(runShortcut(press('z', ctrl), field, actions, view)).toBe(false);
    expect(runShortcut(press('f'), field, actions, view)).toBe(false);
    expect(undone).toBe(0);
    expect(runShortcut(press('f'), window, actions, view)).toBe(true);
    expect(undone).toBe(1);
    expect(runShortcut(press('k', ctrl), field, actions, view)).toBe(true);
    expect(view.dialog).toBe('palette');
  });

  it('stop while a dialog is open, except the palette key that closes the palette', () => {
    const { actions, view } = shell();
    runShortcut(press('k', ctrl), window, actions, view);
    expect(view.dialog).toBe('palette');
    expect(runShortcut(press('b', ctrl), field, actions, view)).toBe(false);
    expect(view.panels.project).toBe('open');
    expect(runShortcut(press('k', ctrl), field, actions, view)).toBe(true);
    expect(view.dialog).toBeNull();

    view.openSettings();
    expect(runShortcut(press('k', ctrl), window, actions, view)).toBe(false);
    expect(view.dialog).toBe('settings');
  });

  it('stop while the problem report is open, also over the palette (F-121)', () => {
    const { actions, view } = shell();
    expect(actions.run('problem.open')).toBe(true);
    expect(runShortcut(press('b', ctrl), window, actions, view)).toBe(false);
    view.togglePalette();
    expect(runShortcut(press('k', ctrl), window, actions, view)).toBe(false);
    expect(view.dialog).toBe('palette');
    expect(view.panels.project).toBe('open');
    // It is open already, so its button has nothing to do.
    expect(actions.isEnabled('problem.open')).toBe(false);
  });

  it('redo by Ctrl+Y as by Ctrl+Shift+Z, but not in a text field, which has an undo of its own', () => {
    const { actions, view } = shell();
    expect(actions.forShortcut('Ctrl+Y')?.id).toBe('edit.redo');
    expect(actions.forShortcut('Ctrl+Shift+Z')?.id).toBe('edit.redo');
    expect(runShortcut(press('y', ctrl), window, actions, view)).toBe(true);
    expect(runShortcut(press('y', ctrl), field, actions, view)).toBe(false);
  });

  it('wait for a click under way when they act on what is picked', async () => {
    const { actions, view } = shell();
    let picked = 'bracket';
    const hidden: string[] = [];
    const own = { label: () => 'parts.hide' as const, enabled: () => picked !== '' };
    actions.register({ ...own, id: 'test.hide', shortcut: 'J', onPicked: true, run: () => hidden.push(picked) });
    let answer = () => {};
    const click = new Promise<void>((done) => (answer = done));
    expect(runShortcut(press('j'), window, actions, view, click)).toBe(true);
    expect(hidden).toEqual([]);
    picked = 'wheel';
    answer();
    await click;
    expect(hidden).toEqual(['wheel']);
    runShortcut(press('j'), window, actions, view);
    expect(hidden).toEqual(['wheel', 'wheel']);
  });

  it('let a disabled action pass its key on, when it says so', () => {
    const { actions, view } = shell();
    let cleared = 0;
    let selected = false;
    actions.register({
      id: 'test.clear',
      label: () => 'selection.clear',
      shortcut: 'Escape',
      enabled: () => selected,
      passWhenDisabled: true,
      run: () => cleared++,
    });
    expect(runShortcut(press('Escape'), window, actions, view)).toBe(false);
    selected = true;
    expect(runShortcut(press('Escape'), window, actions, view)).toBe(true);
    expect(cleared).toBe(1);
    // In a text field the key stays with the field.
    expect(runShortcut(press('Escape'), field, actions, view)).toBe(false);
    expect(cleared).toBe(1);
  });
});
