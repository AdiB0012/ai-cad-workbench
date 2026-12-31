import { afterEach, describe, expect, it } from 'vitest';
import { Actions } from './actions';
import { registerAnalyzeActions } from './analyze-actions';
import { BAR_TOOLS, toolSentence, type BarTool } from './bar-tools';
import { CoreState } from './core-state.svelte';
import { createMockCore } from './core/mock';
import { LOCALES, setLocale, t } from './i18n/index.svelte';
import { registerLayoutActions } from './layout-actions';
import { registerDesignActions } from './menu/design-bar';
import { EditMenu } from './menu/edit-menu.svelte';
import { registerOptimizeActions } from './optimize-actions';
import { registerPlateActions } from './plate-actions';
import { registerPrintDialogs } from './print-dialog';
import { registerPrintActions, registerPrintRows } from './print-actions';
import { registerExportActions } from './project-actions';
import { TOOL_ICONS } from './tool-icons';
import { toolPictures } from './tool-pictures';
import { View } from './view.svelte';

const TOOLS: BarTool[] = Object.values(BAR_TOOLS).flat();

/** The points of an SVG path, which holds only lines. */
const points = (d: string): [number, number][] => [...d.matchAll(/(-?[\d.]+) (-?[\d.]+)/g)].map((m) => [Number(m[1]), Number(m[2])]);

afterEach(() => setLocale('en'));

describe('every tool of the bars', () => {
  it('has an icon of its own', () => {
    const icons = TOOLS.map((tool) => JSON.stringify(TOOL_ICONS[tool]));
    TOOLS.forEach((tool, i) => {
      expect(TOOL_ICONS[tool].lines, tool).toMatch(/^M/);
      expect(icons.indexOf(icons[i]!), tool).toBe(i);
    });
    expect(Object.keys(TOOL_ICONS).sort()).toEqual([...TOOLS].sort());
  });

  it('has a picture of before and one of after, which differ, with nothing cut off', () => {
    for (const tool of TOOLS) {
      const { before, after } = toolPictures(tool);
      expect(before, tool).not.toEqual(after);
      // Both are drawn at one scale about one place, so what stays the same stays where it is.
      expect(before.picture.viewBox, tool).toBe(after.picture.viewBox);
      for (const { picture } of [before, after]) {
        expect(picture.shapes.length, tool).toBeGreaterThan(1);
        const [x, y, width, height] = picture.viewBox.split(' ').map(Number) as [number, number, number, number];
        for (const [u, v] of picture.shapes.flatMap((shape) => points(shape.d))) {
          expect(u >= x && u <= x + width && v >= y && v <= y + height, `${tool} at ${u} ${v}`).toBe(true);
        }
      }
    }
  });

  it('is told in one short sentence, in every language', () => {
    for (const lang of LOCALES) {
      setLocale(lang);
      for (const tool of TOOLS) {
        expect(t(toolSentence(tool)), `${lang}:${tool}`).toMatch(/^\p{Lu}[^.!?]{15,125}\.$/u);
      }
    }
  });
});

describe('a grey tool', () => {
  /** The actions of the four bars, on a mocked project or on none. */
  async function open(project: string | null) {
    const core = createMockCore();
    const state = new CoreState(core);
    await state.start();
    await state.loadTools();
    if (project) await state.run('project_open', { folder: `/projects/${project}` });
    const actions = new Actions();
    const view = new View();
    const menu = new EditMenu();
    registerDesignActions(actions, state, view, menu);
    registerLayoutActions(actions, state, view);
    registerPrintActions(actions, state, view);
    registerOptimizeActions(actions, state, view);
    registerPlateActions(actions, state, view);
    registerAnalyzeActions(actions, state, view);
    registerPrintRows(actions, state, view);
    registerPrintDialogs(actions, state, view);
    for (const { id } of state.parts) registerExportActions(actions, state, view, menu, id);
    const ids = actions.all().map(({ id }) => id);
    /** The action behind each tool, as its bar has it. */
    const behind = (tool: BarTool): string[] => {
      const own: Partial<Record<BarTool, string>> = { skeleton: 'layout.addElement', place: 'layout.addPlace', export: 'export.slicer.', open: 'slicer.open.', print: 'print.dialog.', mark: 'print.record.' };
      const name = own[tool] ?? ids.find((id) => /^(design|layout|prep|analyze)\./.test(id) && id.endsWith(`.${tool}`))!;
      return name.endsWith('.') ? state.parts.map(({ id }) => name + id) : [name];
    };
    /** The grey tools with what their cards say. */
    const grey = () =>
      TOOLS.flatMap((tool) => behind(tool).filter((id) => !actions.isEnabled(id)).map((id) => [tool, actions.get(id).why?.() ?? null] as const));
    return { core, state, menu, grey };
  }

  it('says what it needs first, without a project, without a part and in one of each kind', async () => {
    // Only Assemble's bar stands above an empty view.
    const none = (await open(null)).grey().filter(([tool]) => (BAR_TOOLS.assemble as readonly BarTool[]).includes(tool));
    expect(none.map(([tool]) => tool)).toEqual(BAR_TOOLS.assemble);
    for (const [tool, why] of none) expect(why, tool).toBe('bar.noProject');

    const { state, grey } = await open(null);
    await state.run('project_create', { folder: '/projects/new' });
    expect(state.project).not.toBeNull();
    expect(state.parts).toEqual([]);
    expect(grey().length).toBeGreaterThan(20);
    for (const [tool, why] of grey()) expect(why, `${tool} without a part`).not.toBeNull();

    for (const project of ['gearbox', 'buggy', 'workshop', 'no-target', 'turned']) {
      for (const [tool, why] of (await open(project)).grey()) expect(why, `${tool} in ${project}`).not.toBeNull();
    }
  });

  it('says that it waits, while a form is sent, a file is written, the assistant works or a change waits', async () => {
    const { core, state, menu, grey } = await open('gearbox');
    /** The reasons there are now, once each tool that is grey has one. */
    const reasons = (when: string) =>
      grey().map(([tool, why]) => {
        expect(why, `${tool} while ${when}`).not.toBeNull();
        return why;
      });

    menu.sending = true;
    expect(reasons('a form is sent').filter((why) => why === 'design.sending')).toHaveLength(BAR_TOOLS.design.length);
    menu.sending = false;

    const letGo = core.hold('export_call');
    const exported = state.exportPart('motor_mount', 'slicer', 'Export');
    await expect.poll(() => state.exporting).not.toBeNull();
    expect(reasons('a file is written')).toContain('bar.exporting');
    letGo();
    await exported;

    const call = (tool: string, input: unknown) => ({ id: tool, tool, input, state: 'ok' as const, code: null, detail: null });
    core.connectModel('Mock model');
    core.scriptReply({ pieces: ['A plan.'], calls: [call('submit_plan', { steps: ['Change it'], assertions: [{ id: 'a1', kind: 'checks_pass' }] })] });
    core.scriptReply({ pieces: ['Building.'], calls: [call('set_parameter', { name: 'base_t', value: '5 mm' })] });
    core.scriptReply({ pieces: ['Done.'] });
    await state.sendMessage('Make the base thicker');
    await expect.poll(() => state.chat.plans[0]?.state).toBe('proposed');
    await state.approvePlan(state.chat.plans[0]!.reply, null);
    await expect.poll(() => state.chat.turn).not.toBeNull();
    expect(reasons('the assistant works').filter((why) => why === 'design.busy')).toHaveLength(BAR_TOOLS.design.length);
    await expect.poll(() => state.pendingChange).not.toBeNull();
    expect(reasons('a change waits').filter((why) => why === 'design.waiting').length).toBeGreaterThanOrEqual(BAR_TOOLS.design.length);
  });
});
