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

  it('does not run a disabled action', () => {
    const actions = new Actions();
    let runs = 0;
    actions.register({ id: 'a', label: () => 'action.undo', run: () => runs++, enabled: () => false });
    expect(actions.run('a')).toBe(false);
    expect(runs).toBe(0);
  });
});

describe('shell actions', () => {
  it('cover modes, panels, theme, undo and redo', () => {
    const actions = new Actions();
    registerShellActions(actions, new View());
    expect(actions.all().map((a) => a.id)).toEqual([
      'checks.showChecks',
      'checks.showHistory',
      'edit.redo',
      'edit.undo',
      'mode.design',
      'mode.print',
      'panel.assistant.expand',
      'panel.assistant.minimize',
      'panel.assistant.toggle',
      'panel.checks.expand',
      'panel.checks.minimize',
      'panel.checks.toggle',
      'panel.project.expand',
      'panel.project.minimize',
      'panel.project.toggle',
      'view.toggleTheme',
    ]);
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
