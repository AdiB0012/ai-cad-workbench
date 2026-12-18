import { describe, expect, it } from 'vitest';
import { View } from './view.svelte';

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
