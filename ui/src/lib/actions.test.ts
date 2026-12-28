import { afterEach, describe, expect, it } from 'vitest';
import { Actions } from './actions';
import { createMockCore } from './core/mock';
import { CoreState } from './core-state.svelte';
import { locale, setLocale } from './i18n/index.svelte';
import { registerProjectActions } from './project-actions';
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

  it('runs an action by its second shortcut too, and frees both on unregister', () => {
    const actions = new Actions();
    const redo = { id: 'a', label: () => 'action.redo' as const, shortcut: 'Ctrl+Shift+Z', alsoShortcut: 'Ctrl+Y', run: () => {} };
    const remove = actions.register(redo);
    expect(actions.forShortcut('Ctrl+Shift+Z')?.id).toBe('a');
    expect(actions.forShortcut('Ctrl+Y')?.id).toBe('a');
    // One that shares either key leaves nothing behind.
    const other = { id: 'b', label: () => 'action.undo' as const, shortcut: 'Ctrl+K', alsoShortcut: 'Ctrl+Y', run: () => {} };
    expect(() => actions.register(other)).toThrow('share the shortcut Ctrl+Y');
    expect(actions.forShortcut('Ctrl+K')).toBeUndefined();
    remove();
    expect(actions.forShortcut('Ctrl+Shift+Z')).toBeUndefined();
    expect(actions.forShortcut('Ctrl+Y')).toBeUndefined();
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
  afterEach(() => setLocale('en'));

  it('cover modes, panels, dialogs, theme and language', () => {
    const actions = new Actions();
    registerShellActions(actions, new View());
    expect(actions.all().map((a) => a.id)).toEqual([
      'checks.showChecks',
      'checks.showHistory',
      'checks.showShopping',
      'checks.showVersions',
      'language.de',
      'language.en',
      'language.toggle',
      'library.open',
      'mode.analyze',
      'mode.assemble',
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
      'panel.resetSizes',
      'problem.open',
      'settings.close',
      'settings.open',
      'settings.section.general',
      'settings.section.materials',
      'settings.section.printers',
      'settings.section.privacy',
      'settings.section.programs',
      'settings.section.project',
      'settings.section.providers',
      'theme.dark',
      'theme.light',
    ]);
  });

  it('switch the language, and name the other one in the toggle (NF-19)', () => {
    const actions = new Actions();
    registerShellActions(actions, new View());
    const toggle = actions.get('language.toggle');
    expect(toggle.title?.()).toBe('language.toggle.toDe');
    expect(actions.get('language.en').pressed?.()).toBe(true);

    actions.run('language.toggle');
    expect(locale()).toBe('de');
    expect(toggle.title?.()).toBe('language.toggle.toEn');
    expect(actions.get('language.de').pressed?.()).toBe(true);

    actions.run('language.en');
    expect(locale()).toBe('en');
    actions.run('language.de');
    actions.run('language.de');
    expect(locale()).toBe('de');
  });

  it('give the modes the shortcuts of their tab positions', () => {
    const actions = new Actions();
    registerShellActions(actions, new View());
    expect(actions.forShortcut('Ctrl+1')?.id).toBe('mode.design');
    expect(actions.forShortcut('Ctrl+2')?.id).toBe('mode.assemble');
    expect(actions.forShortcut('Ctrl+3')?.id).toBe('mode.print');
    expect(actions.forShortcut('Ctrl+K')?.id).toBe('palette.toggle');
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

    expect(actions.get('theme.light').pressed?.()).toBe(true);
    actions.run('theme.dark');
    expect(view.theme).toBe('dark');
    expect(actions.get('theme.dark').pressed?.()).toBe(true);
    actions.run('theme.light');
    expect(view.theme).toBe('light');
    expect(actions.get('theme.light').pressed?.()).toBe(true);
    expect(actions.get('theme.dark').pressed?.()).toBe(false);
  });
});

describe('project actions', () => {
  function project() {
    const core = createMockCore();
    const state = new CoreState(core);
    const actions = new Actions();
    const view = new View();
    registerProjectActions(actions, state, view);
    return { core, state, view, actions };
  }

  it('cover new, open, close, undo, redo, the picked feature and the recovery answer', () => {
    const { actions } = project();
    expect(actions.all().map((a) => a.id)).toEqual([
      'assistant.looks',
      'edit.redo',
      'edit.undo',
      'feature.moveDown',
      'feature.moveUp',
      'feature.suppress',
      'keys.remove.anthropic',
      'keys.remove.openai_compatible',
      'model.check',
      'model.discover',
      'notice.dismiss',
      'privacy.localOnly',
      'project.close',
      'project.new',
      'project.open',
      'recovery.discard',
      'recovery.restore',
    ]);
    expect(actions.forShortcut('Ctrl+Z')?.id).toBe('edit.undo');
    expect(actions.forShortcut('Ctrl+Shift+Z')?.id).toBe('edit.redo');
    expect(actions.forShortcut('Ctrl+N')?.id).toBe('project.new');
    expect(actions.forShortcut('Ctrl+O')?.id).toBe('project.open');
  });

  it('switch local-only mode through the core and show its state (F-304)', async () => {
    const { core, state, actions } = project();
    await state.start();
    expect(actions.get('privacy.localOnly').pressed?.()).toBe(false);
    actions.run('privacy.localOnly');
    await expect.poll(() => actions.get('privacy.localOnly').pressed?.()).toBe(true);
    actions.run('privacy.localOnly');
    await expect.poll(() => actions.get('privacy.localOnly').pressed?.()).toBe(false);
    expect(core.calls.filter((c) => c.command === 'privacy_set_local_only').map((c) => c.args)).toEqual([
      { on: true },
      { on: false },
    ]);
  });

  it('ask Claude Code and the local server through the core, and not in local-only mode (F-313, F-304)', async () => {
    const { core, state, actions } = project();
    await state.start();
    actions.run('model.check');
    await expect.poll(() => state.models.claude_code.version).toBe('2.1.353 (Claude Code)');
    actions.run('model.discover');
    await expect.poll(() => state.models.openai_compatible.found[0]?.models).toEqual(['llama3.2:3b', 'qwen3-vl:8b']);
    await state.setLocalOnly(true);
    expect(actions.isEnabled('model.check')).toBe(false);
    // The local server stays in reach.
    expect(actions.isEnabled('model.discover')).toBe(true);
    expect(core.calls.filter((c) => c.command === 'models_discover').map((c) => c.args)).toEqual([
      { base_url: 'http://localhost:11434/v1' },
    ]);
  });

  it('remove a provider key through the core once one is saved (F-306)', async () => {
    const { core, state, actions } = project();
    await state.start();
    expect(actions.isEnabled('keys.remove.anthropic')).toBe(false);
    await state.saveKey('anthropic', 'sk-test-0123456789');
    expect(actions.isEnabled('keys.remove.anthropic')).toBe(true);
    expect(actions.isEnabled('keys.remove.openai_compatible')).toBe(false);
    actions.run('keys.remove.anthropic');
    await expect.poll(() => actions.isEnabled('keys.remove.anthropic')).toBe(false);
    expect(core.calls.filter((c) => c.command.startsWith('keys_')).map((c) => c.command)).toEqual([
      'keys_save',
      'keys_remove',
    ]);
  });

  it('follow the core state, and send undo based on the model revision', async () => {
    const { core, state, actions } = project();
    await state.start();
    expect(actions.isEnabled('edit.undo')).toBe(false);
    expect(actions.isEnabled('project.close')).toBe(false);

    core.pickFolder('/projects/gearbox');
    actions.run('project.open');
    await expect.poll(() => state.project?.name).toBe('gearbox');
    expect(core.calls.find((c) => c.command === 'project_pick_folder')?.args).toEqual({
      title: 'Choose a project folder',
    });
    expect(actions.isEnabled('edit.undo')).toBe(true);
    expect(actions.isEnabled('edit.redo')).toBe(false);

    actions.run('edit.undo');
    await expect.poll(() => state.history.redo).toEqual(['Set plate_h']);
    expect(core.calls.at(-1)).toEqual({ command: 'edit_undo', args: { based_on: 0 } });
    actions.run('edit.redo');
    await expect.poll(() => state.history.redo).toEqual([]);
    expect(core.calls.at(-1)).toEqual({ command: 'edit_redo', args: { based_on: 1 } });

    actions.run('project.close');
    await expect.poll(() => state.project).toBeNull();
  });

  it('wait for the recovery answer before anything else', async () => {
    const { core, state, actions } = project();
    await state.start();
    await state.run('project_open', { folder: '/projects/cut-off' });
    expect(state.recovery?.can_discard).toBe(false);
    expect(actions.isEnabled('project.new')).toBe(false);
    expect(actions.isEnabled('project.open')).toBe(false);
    expect(actions.isEnabled('recovery.discard')).toBe(false);
    expect(actions.isEnabled('recovery.restore')).toBe(true);

    actions.run('recovery.restore');
    await expect.poll(() => state.recovery).toBeNull();
    // Undo does not reach over a restart, as in the core.
    expect(state.history.undo).toEqual([]);
    expect(core.calls.at(-1)).toEqual({ command: 'project_recover', args: { restore: true } });
  });

  it('suppress and move the picked feature through set_feature', async () => {
    const { core, state, actions } = project();
    await state.start();
    await state.run('project_open', { folder: '/projects/gearbox' });
    expect(actions.isEnabled('feature.suppress')).toBe(false);

    state.select('motor_mount', 'corners');
    expect(actions.isEnabled('feature.moveUp')).toBe(true);
    expect(actions.isEnabled('feature.moveDown')).toBe(false);
    expect(actions.get('feature.suppress').pressed?.()).toBe(false);

    actions.run('feature.suppress');
    await expect.poll(() => state.selection?.feature.suppressed).toBe(true);
    expect(core.calls.at(-1)).toEqual({
      command: 'edit_call',
      args: {
        tool: 'set_feature',
        input: { part: 'motor_mount', id: 'corners', suppressed: true },
        label: 'Suppress Motor mount · Corners',
        based_on: 0,
      },
    });
    expect(actions.get('feature.suppress').pressed?.()).toBe(true);

    actions.run('feature.moveUp');
    await expect.poll(() => state.selection?.index).toBe(2);
    expect(core.calls.at(-1)?.args).toMatchObject({ input: { move_after: 'base' }, based_on: 1 });
    expect(state.history.undo.slice(0, 2)).toEqual(['Move Motor mount · Corners', 'Suppress Motor mount · Corners']);

    // A refused move answers with the tool's error and changes nothing.
    actions.run('feature.moveUp');
    expect(state.pending).toBe(1);
    await expect.poll(() => state.pending).toBe(0);
    expect(core.calls.at(-1)?.args).toMatchObject({ input: { move_after: 'outline' } });
    expect(state.selection?.index).toBe(2);
    expect(state.failure).toBeNull();

    state.select('motor_mount', 'outline');
    expect(actions.isEnabled('feature.moveUp')).toBe(false);
    state.select('motor_mount', 'gone');
    expect(state.selection).toBeNull();
    expect(actions.isEnabled('feature.suppress')).toBe(false);
  });

  it('leave the state alone when the picker is cancelled', async () => {
    const { core, state, view, actions } = project();
    await state.start();
    // F-413: what a new project starts from comes first, and its folder last.
    actions.run('project.new');
    expect(view.dialog).toBe('newProject');
    expect(actions.isEnabled('project.new')).toBe(false);
    expect(await state.pickAndCreate('Choose', null)).toBe(false);
    await expect.poll(() => core.calls.some((c) => c.command === 'project_pick_folder')).toBe(true);
    await Promise.resolve();
    expect(core.calls.some((c) => c.command === 'project_create')).toBe(false);
    expect(state.failure).toBeNull();
  });
});
