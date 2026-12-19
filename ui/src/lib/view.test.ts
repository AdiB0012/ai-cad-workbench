import { describe, expect, it } from 'vitest';
import { PANEL_SIZES, View, panelRoom } from './view.svelte';

describe('view state', () => {
  it('starts with every panel open in Design', () => {
    const view = new View();
    expect(view.mode).toBe('design');
    expect(view.panels).toEqual({ project: 'open', assistant: 'open', checks: 'open' });
  });

  it('the header toggle hides an open panel and shows a minimized one', () => {
    const view = new View();
    view.togglePanel('project');
    expect(view.panels.project).toBe('hidden');
    view.togglePanel('project');
    expect(view.panels.project).toBe('open');
    view.minimize('assistant');
    expect(view.panels.assistant).toBe('minimized');
    view.togglePanel('assistant');
    expect(view.panels.assistant).toBe('open');
  });

  it('resizes a panel within its limits and puts every panel back', () => {
    const view = new View();
    const initial = {
      project: PANEL_SIZES.project.initial,
      assistant: PANEL_SIZES.assistant.initial,
      checks: PANEL_SIZES.checks.initial,
    };
    expect(view.sizes).toEqual(initial);
    view.resize('project', 333.4);
    expect(view.sizes.project).toBe(333);
    view.resize('project', 10);
    expect(view.sizes.project).toBe(PANEL_SIZES.project.min);
    view.resize('assistant', 5000);
    expect(view.sizes.assistant).toBe(PANEL_SIZES.assistant.max);
    view.resize('checks', 300);
    expect(view.sizes.checks).toBe(300);
    view.resetSizes();
    expect(view.sizes).toEqual(initial);
  });

  it('never gives a panel more than the window leaves it', () => {
    // A third of a 1440 px window beside the viewport, two fifths of 900 px below it.
    expect(panelRoom('assistant', 1440, 900)).toBe(480);
    expect(panelRoom('project', 1440, 900)).toBe(480);
    expect(panelRoom('checks', 1440, 900)).toBe(360);
    // Never below the minimum, never above the panel's own limit.
    expect(panelRoom('assistant', 600, 900)).toBe(PANEL_SIZES.assistant.min);
    expect(panelRoom('project', 4000, 900)).toBe(PANEL_SIZES.project.max);
    const view = new View();
    view.resize('assistant', 720, 480);
    expect(view.sizes.assistant).toBe(480);
    // A size kept from a wider window shows only as much as there is room for.
    view.resize('project', 500);
    expect(view.shown('project', 400)).toBe(400);
    expect(view.shown('project', 600)).toBe(500);
  });

  it('switches theme', () => {
    const view = new View('dark');
    view.setTheme('light');
    expect(view.theme).toBe('light');
    view.setTheme('dark');
    expect(view.theme).toBe('dark');
    view.setTheme('dark');
    expect(view.theme).toBe('dark');
  });
});
