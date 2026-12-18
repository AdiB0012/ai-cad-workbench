import { describe, expect, it } from 'vitest';
import { Actions } from './actions';
import { registerShellActions } from './shell-actions';
import { View } from './view.svelte';

describe('action registry', () => {
  it('refuses an id twice and unregisters cleanly', () => {
    const actions = new Actions();
    const remove = actions.register({ id: 'a', label: () => 'action.undo', run: () => {} });
    expect(() => actions.register({ id: 'a', label: () => 'action.undo', run: () => {} })).toThrow('twice');
    remove();
    expect(actions.has('a')).toBe(false);
    expect(() => actions.get('a')).toThrow('no action a');
  });

  it('refuses a malformed or shared shortcut and frees it on unregister', () => {
    const actions = new Actions();
    expect(() => actions.register({ id: 'a', label: () => 'action.undo', shortcut: 'ctrl+k', run: () => {} })).toThrow(
      'malformed',
    );
    const remove = actions.register({ id: 'b', label: () => 'action.undo', shortcut: 'Ctrl+K', run: () => {} });
    expect(actions.forShortcut('Ctrl+K')?.id).toBe('b');
    expect(() => actions.register({ id: 'c', label: () => 'action.undo', shortcut: 'Ctrl+K', run: () => {} })).toThrow(
      'share the shortcut Ctrl+K',
    );
    expect(actions.has('c')).toBe(false);
    remove();
    expect(actions.forShortcut('Ctrl+K')).toBeUndefined();
    actions.register({ id: 'c', label: () => 'action.undo', shortcut: 'Ctrl+K', run: () => {} });
    expect(actions.forShortcut('Ctrl+K')?.id).toBe('c');
  });

  it('does not run a disabled action', () => {
    const actions = new Actions();
    let runs = 0;
    actions.register({ id: 'a', label: () => 'action.undo', run: () => runs++, enabled: () => false });
    expect(actions.run('a')).toBe(false);
    expect(runs).toBe(0);
  });
});

describe('shell actions', () => {
  it('cover modes, panels, dialogs, theme, undo and redo', () => {
    const actions = new Actions();
    registerShellActions(actions, new View());
    expect(actions.all().map((a) => a.id)).toEqual([
      'checks.showChecks',
      'checks.showHistory',
      'edit.redo',
      'edit.undo',
      'mode.design',
      'mode.print',
      'palette.toggle',
      'panel.assistant.expand',
      'panel.assistant.minimize',
      'panel.assistant.toggle',
      'panel.checks.expand',
      'panel.checks.minimize',
      'panel.checks.toggle',
      'panel.project.expand',
      'panel.project.minimize',
      'panel.project.toggle',
      'settings.close',
      'settings.open',
      'settings.section.components',
      'settings.section.materials',
      'settings.section.printers',
      'settings.section.privacy',
      'settings.section.providers',
      'view.toggleTheme',
    ]);
  });

  it('give the modes the shortcuts of their tab positions', () => {
    const actions = new Actions();
    registerShellActions(actions, new View());
    expect(actions.forShortcut('Ctrl+1')?.id).toBe('mode.design');
    expect(actions.forShortcut('Ctrl+2')?.id).toBe('mode.print');
    expect(actions.forShortcut('Ctrl+K')?.id).toBe('palette.toggle');
    expect(actions.forShortcut('Ctrl+Z')?.id).toBe('edit.undo');
  });

  it('open the settings at a section and keep the palette off the settings', () => {
    const actions = new Actions();
    const view = new View();
    registerShellActions(actions, view);
    actions.run('settings.section.privacy');
    expect(view.dialog).toBe('settings');
    expect(view.settingsSection).toBe('privacy');
    expect(actions.get('settings.section.privacy').pressed?.()).toBe(true);
    expect(actions.isEnabled('palette.toggle')).toBe(false);
    expect(actions.run('settings.close')).toBe(true);
    expect(view.dialog).toBeNull();
    expect(actions.isEnabled('settings.close')).toBe(false);
    actions.run('settings.open');
    expect(view.settingsSection).toBe('privacy');
  });

  it('drive the view state', () => {
    const actions = new Actions();
    const view = new View('light');
    registerShellActions(actions, view);

    actions.run('mode.print');
    expect(view.mode).toBe('print');
    expect(actions.get('mode.print').pressed?.()).toBe(true);

    expect(actions.isEnabled('panel.project.expand')).toBe(false);
    actions.run('panel.project.minimize');
    expect(view.panels.project).toBe('minimized');
    expect(actions.isEnabled('panel.project.minimize')).toBe(false);
    actions.run('panel.project.expand');
    expect(view.panels.project).toBe('open');

    expect(actions.get('view.toggleTheme').label()).toBe('theme.toDark');
    actions.run('view.toggleTheme');
    expect(view.theme).toBe('dark');
    expect(actions.get('view.toggleTheme').label()).toBe('theme.toLight');

    expect(actions.run('edit.undo')).toBe(false);
  });
});
