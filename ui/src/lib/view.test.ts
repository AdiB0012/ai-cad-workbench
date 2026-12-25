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
    // What the app keeps of them is what the user changed.
    expect(view.resized).toEqual({ project: PANEL_SIZES.project.min, assistant: PANEL_SIZES.assistant.max, checks: 300 });
    view.resize('checks', initial.checks);
    expect(view.resized).toEqual({ project: PANEL_SIZES.project.min, assistant: PANEL_SIZES.assistant.max });
    view.resetSizes();
    expect(view.sizes).toEqual(initial);
    expect(view.resized).toEqual({});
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

  it('shows the prints of a part beside the assistant in Print prep, and in the project panel elsewhere (F-903)', () => {
    const view = new View();
    view.togglePanel('project');
    view.show({ part: 'mount', print: 1 });
    expect(view.panels.project).toBe('open');
    expect(view.showsFit).toBe(false);

    view.mode = 'print';
    view.minimize('assistant');
    view.show({ part: 'mount', print: 1 });
    expect(view.showsFit).toBe(true);
    expect(view.panels.assistant).toBe('open');
    // A request the window writes for the user goes to the conversation, so that shows.
    view.writeRequest('Make it thicker');
    expect(view.showsFit).toBe(false);
    view.sideTab = 'fit';
    // The other modes have the assistant alone there.
    view.mode = 'design';
    expect(view.showsFit).toBe(false);
  });

  it('shows the assistant beside the plan by itself, and leaves the panels of the workspace as they were (F-901)', () => {
    const view = new View();
    view.minimize('project');
    view.openPlan();
    // The plan opens alone.
    expect([view.shows('project'), view.shows('assistant'), view.shows('checks')]).toEqual(['hidden', 'hidden', 'hidden']);
    view.togglePanel('assistant');
    expect([view.planOpen, view.shows('assistant')]).toEqual([true, 'open']);
    view.minimize('assistant');
    expect(view.shows('assistant')).toBe('hidden');
    view.writeRequest('Plan a car');
    expect([view.planOpen, view.shows('assistant')]).toEqual([true, 'open']);
    // Opened again, it is alone again.
    view.editPlan('nose');
    view.openPlan();
    expect([view.shows('assistant'), view.planEditing, view.planEntry]).toEqual(['hidden', false, null]);
    expect(view.panels).toEqual({ project: 'minimized', assistant: 'open', checks: 'open' });
    // The other panels are in the workspace, so that shows.
    view.togglePanel('project');
    expect([view.planOpen, view.shows('project')]).toEqual([false, 'open']);
  });

  it('goes to the workspace to show a part, a print or the results of a mode (F-901)', () => {
    const ways: ((view: View) => void)[] = [
      (view) => view.show({ part: 'nose', check: 'overhang' }),
      (view) => view.frame('nose', null),
      (view) => view.showPrints(),
      (view) => view.showInspector(),
      (view) => view.showResults(),
    ];
    for (const way of ways) {
      const view = new View();
      view.openPlan();
      way(view);
      expect(view.planOpen, String(way)).toBe(false);
    }
    // Beside the plan stands the assistant, whatever the mode has in its place.
    const view = new View();
    view.showResults();
    expect(view.showsResults).toBe(true);
    view.openPlan();
    expect(view.showsResults).toBe(false);
  });

  it('has a tab for the print records in Print prep alone (F-903)', () => {
    const view = new View();
    view.mode = 'print';
    view.bottomTab = 'prints';
    expect(view.shownTab).toBe('prints');
    view.mode = 'assemble';
    expect(view.shownTab).toBe('checks');
    view.mode = 'print';
    expect(view.shownTab).toBe('prints');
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

  it('hides parts, shows only some and shows them again (F-109)', () => {
    const view = new View();
    const all = ['nose', 'wheel', 'wing'];
    view.setHidden(['nose'], true);
    expect([...view.hidden]).toEqual(['nose']);
    expect(view.showsOnly(['wheel', 'wing'], all)).toBe(true);
    expect(view.showsOnly(['wheel'], all)).toBe(false);
    view.showOnly(['nose'], all);
    expect([...view.hidden].sort()).toEqual(['wheel', 'wing']);
    expect(view.showsOnly(['nose'], all)).toBe(true);
    view.setHidden(all, false);
    expect(view.hidden.size).toBe(0);
    // Every part in view is not "only these", and neither is a part that has no others.
    expect(view.showsOnly(all, all)).toBe(false);
    expect(view.showsOnly([], all)).toBe(false);
  });

  it('forgets a hidden part that is gone from the model', () => {
    const view = new View();
    view.setHidden(['nose', 'wheel'], true);
    view.keepHidden(['wheel', 'wing']);
    expect([...view.hidden]).toEqual(['wheel']);
  });

  it('shows a hidden part again when a finding or a next step points at it', () => {
    const view = new View();
    view.setHidden(['nose', 'wheel', 'wing'], true);
    view.frame('nose', ['body.end']);
    expect([...view.hidden]).toEqual(['wheel', 'wing']);
    view.show({ part: 'wheel', check: 'overhang' });
    expect([...view.hidden]).toEqual(['wing']);
    // What a new target changed names no single part.
    view.show('targetChange');
    expect([...view.hidden]).toEqual(['wing']);
    view.show({ part: 'wing', print: 1 });
    expect(view.hidden.size).toBe(0);
  });
});
