import { describe, expect, it } from 'vitest';
import { PANEL_WIDTHS, View } from './view.svelte';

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

  it('resizes a side panel within its limits and puts both back', () => {
    const view = new View();
    expect(view.widths).toEqual({
      project: PANEL_WIDTHS.project.initial,
      assistant: PANEL_WIDTHS.assistant.initial,
    });
    view.resize('project', 333.4);
    expect(view.widths.project).toBe(333);
    view.resize('project', 10);
    expect(view.widths.project).toBe(PANEL_WIDTHS.project.min);
    view.resize('assistant', 5000);
    expect(view.widths.assistant).toBe(PANEL_WIDTHS.assistant.max);
    view.resetWidths();
    expect(view.widths).toEqual({
      project: PANEL_WIDTHS.project.initial,
      assistant: PANEL_WIDTHS.assistant.initial,
    });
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
