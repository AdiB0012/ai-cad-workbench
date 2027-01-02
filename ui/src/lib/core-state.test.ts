import { describe, expect, it, vi } from 'vitest';
import { NO_ORDER } from './assembly-order';
import { NO_BALANCE } from './balance';
import { NO_COLLISIONS } from './collisions';
import { createMockCore, defaultModels, emptyChat } from './core/mock';
import { noAnalysis } from './core/mock-analysis';
import { noShopping } from './core/mock-shopping';
import { mockFits } from './core/mock-fits';
import { MockPrinters } from './core/mock-printers';
import { mockResolution } from './core/mock-resolution';
import type { CommandName, Core, Patch, Slices, Snapshot } from './core/types';
import { CoreState } from './core-state.svelte';
import { NO_WAYS } from './on-the-way';

const PRINTERS = new MockPrinters();

const EMPTY: Slices = {
  project: null,
  parts: [],
  parameters: [],
  bought: [],
  analysis: noAnalysis(),
  shopping: noShopping(),
  skeleton: [],
  interfaces: [],
  places: [],
  joints: [],
  steering: [],
  layout: null,
  collisions: NO_COLLISIONS,
  assembly_order: NO_ORDER,
  vehicle: { measures: [], left_out: [] },
  balance: NO_BALANCE,
  on_the_way: NO_WAYS,
  plates: [],
  build_plates: { plates: [], parts: [], to_arrange: [] },
  plan: { items: [], questions: [], next: [], unplanned: [] },
  decisions: [],
  history: { undo: [], redo: [], stamp: 0, reading: false },
  recovery: null,
  meshes: [],
  selection: [],
  chat: emptyChat(null),
  chats: { items: [], current: null, save_error: null, foreign: false },
  privacy: { local_only: false, connections: [], dropped: 0, settings_error: null },
  clients: { on: false, state: 'off', error: null, address: null, unkept: null, connected: [] },
  keys: { providers: [], error: null },
  models: defaultModels(),
  preview: null,
  fixes: null,
  optimize: null,
  printers: PRINTERS.view(),
  fits: mockFits(PRINTERS.view().printers, new Map()),
  costs: { month: null, providers: [], project: { tokens: 0, cost_usd: 0, unpriced_tokens: 0 }, error: null },
  benchmark: { offers: [], running: null, runs: [], error: null },
  materials: { materials: [], editable: false, error: null },
  components: { components: [], editable: false, error: null },
  component_files: { open: false, over: false, step_file: null, datasheet: null, refused: null, fields: [], loose: [] },
  imports: { one_to: 1, followed: false, files: [], blueprints: [], traces: [] },
  versions: { variants: [], versions: [], comparing: null },
  targets: { printers: [], materials: [] },
  checks: [],
  rebuild: null,
  target_change: null,
  first_run: { open: false, printer_picked: false, printable_s: null },
  slicer: { looked: false, found: [], chosen: null, in_use: null, connect: false, support_angle_deg: null },
  slicing: { on: true, currency: 'EUR', prices: {}, parts: [], plates: [], test_piece: null },
  print: null,
  splitting: { mode: 'ask', offer: null },
  last_run: null,
  recent: { items: [], error: null },
  panel: { closed: [], sizes: {} },
};

function project(name: string, revision = 0): Slices['project'] {
  return { name, folder: `/projects/${name}`, revision, saved: true, save_error: null, made_for: null, resolution: mockResolution('fine', null) };
}

/** A core whose snapshots and patches the test hands out. */
function scriptedCore(snapshots: Snapshot[]) {
  let handler: ((patch: Patch) => void) | null = null;
  const asked: CommandName[] = [];
  // While set, the next snapshot answer waits for it.
  let gate: Promise<void> | null = null;
  const core: Core = {
    async invoke(command) {
      asked.push(command);
      if (command !== 'project_snapshot') {
        throw new Error(`unexpected ${command}`);
      }
      if (gate) await gate;
      const next = snapshots.shift();
      if (!next) throw new Error('no snapshot left');
      return next as never;
    },
    mesh() {
      return Promise.reject(new Error('no meshes here'));
    },
    image() {
      return Promise.reject(new Error('no images here'));
    },
    listen(event, h) {
      if (event !== 'state:patch') return Promise.resolve(() => {});
      handler = h as (patch: Patch) => void;
      return Promise.resolve(() => (handler = null));
    },
  };
  return {
    core,
    asked,
    send: (patch: Patch) => handler?.(patch),
    hold: () => {
      let open = () => {};
      gate = new Promise<void>((resolve) => (open = resolve));
      return () => {
        gate = null;
        open();
      };
    },
  };
}

describe('core state', () => {
  it('starts from a snapshot and takes the patches that follow it', async () => {
    const { core, asked, send } = scriptedCore([{ revision: 3, slices: { ...EMPTY, project: project('gearbox') } }]);
    const state = new CoreState(core);
    await state.start();
    expect(state.revision).toBe(3);
    expect(state.project?.name).toBe('gearbox');

    send({ base: 3, revision: 4, set: { history: { undo: ['Set base_t'], redo: [], stamp: 1, reading: false } } });
    expect(state.revision).toBe(4);
    expect(state.history.undo).toEqual(['Set base_t']);
    // Only the slices in the patch change.
    expect(state.project?.name).toBe('gearbox');
    expect(asked).toEqual(['project_snapshot']);
  });

  it('drops a patch it already holds', async () => {
    const { core, asked, send } = scriptedCore([{ revision: 2, slices: { ...EMPTY, project: project('gearbox') } }]);
    const state = new CoreState(core);
    await state.start();
    send({ base: 1, revision: 2, set: { project: project('old') } });
    send({ base: 0, revision: 1, set: { project: null } });
    expect(state.project?.name).toBe('gearbox');
    expect(asked).toEqual(['project_snapshot']);
  });

  it('asks for a snapshot when a revision is missing', async () => {
    const { core, asked, send } = scriptedCore([
      { revision: 0, slices: EMPTY },
      { revision: 7, slices: { ...EMPTY, project: project('chassis', 5) } },
    ]);
    const state = new CoreState(core);
    await state.start();
    send({ base: 6, revision: 7, set: { project: project('chassis', 5) } });
    await expect.poll(() => state.revision).toBe(7);
    expect(state.project?.name).toBe('chassis');
    expect(asked).toEqual(['project_snapshot', 'project_snapshot']);
  });

  it('asks again when a newer patch overtakes the snapshot', async () => {
    const { core, asked, send, hold } = scriptedCore([
      { revision: 0, slices: EMPTY },
      { revision: 5, slices: { ...EMPTY, project: project('a') } },
      { revision: 6, slices: { ...EMPTY, project: project('b') } },
    ]);
    const state = new CoreState(core);
    await state.start();
    const release = hold();
    send({ base: 4, revision: 5, set: { project: project('a') } });
    // Revision 6 comes while the snapshot is under way and cannot follow 0.
    send({ base: 5, revision: 6, set: { project: project('b') } });
    release();
    await expect.poll(() => state.revision).toBe(6);
    expect(state.project?.name).toBe('b');
    expect(asked).toEqual(['project_snapshot', 'project_snapshot', 'project_snapshot']);
  });

  it('shows a failed command and clears it when the next one works', async () => {
    const core = createMockCore();
    const state = new CoreState(core);
    await state.start();
    expect(await state.run('project_open', { folder: '/nowhere' })).toBe(false);
    expect(state.failure).toEqual({ code: 'not_a_project', detail: '/nowhere holds no project' });
    expect(state.pending).toBe(0);

    expect(await state.run('project_open', { folder: '/projects/gearbox' })).toBe(true);
    expect(state.failure).toBeNull();
    expect(state.project?.name).toBe('gearbox');
  });

  it('names an error that is no failure of the core as unknown', async () => {
    const core: Core = { ...createMockCore(), invoke: () => Promise.reject(new Error('IPC lost')) };
    const state = new CoreState(core);
    expect(await state.run('project_close')).toBe(false);
    expect(state.failure?.detail).toBe('Error: IPC lost');
    expect(state.failure?.code).toBe('unknown');
    state.dismissFailure();
    expect(state.failure).toBeNull();
  });

  it('sends quick undos one after another, each based on the state the last one left', async () => {
    const core = createMockCore();
    const state = new CoreState(core);
    await state.start();
    await state.run('project_open', { folder: '/projects/gearbox' });
    expect(state.project?.revision).toBe(0);

    const first = state.undo();
    const second = state.undo();
    expect(await Promise.all([first, second])).toEqual([true, true]);
    expect(state.failure).toBeNull();
    expect(state.history).toMatchObject({ undo: [], redo: ['Set base_t', 'Set plate_h'] });
    expect(core.calls.filter((c) => c.command === 'edit_undo').map((c) => c.args)).toEqual([
      { based_on: 0 },
      { based_on: 1 },
    ]);
  });

  it('waits for the patch of a command before it says the command is done', async () => {
    const core = createMockCore();
    const state = new CoreState(core);
    await state.start();
    // The mocked core answers first and sends the patch after.
    expect(await state.run('project_open', { folder: '/projects/gearbox' })).toBe(true);
    expect(state.project?.name).toBe('gearbox');
  });

  it('asks for a snapshot when the patch of its own command never comes', async () => {
    const core = createMockCore();
    const state = new CoreState(core);
    await state.start();
    core.dropPatches(1);
    expect(await state.run('project_open', { folder: '/projects/gearbox' })).toBe(true);
    expect(state.project?.name).toBe('gearbox');
    expect(core.calls.filter((c) => c.command === 'project_snapshot')).toHaveLength(2);
  });

  it('counts commands under way, so the window can say it is busy (NF-05)', async () => {
    const core = createMockCore();
    core.slow('project_open', 30);
    const state = new CoreState(core);
    await state.start();
    const opening = state.run('project_open', { folder: '/projects/gearbox' });
    expect(state.pending).toBe(1);
    await opening;
    expect(state.pending).toBe(0);
  });

  it('sends Stop at once, not behind a command that waits in the core, and says it stops until the core answers (F-309, NF-05)', async () => {
    const core = createMockCore(undefined, undefined, undefined, 'Mock model');
    const state = new CoreState(core);
    await state.start();
    await state.run('project_open', { folder: '/projects/gearbox' });
    core.scriptReply({ pieces: ['Let me think'], end: 'hang' });
    await state.run('chat_send', { text: 'Design a gearbox.' });
    expect(state.chat.turn).not.toBeNull();

    // A command that waits in the core, as behind a tool call of the turn,
    // and a stop whose answer waits for that call to end.
    core.slow('problem_dismiss', 400);
    core.slow('chat_stop', 40);
    const waiting = state.dismissLastRun();
    await vi.waitFor(() => expect(core.calls.at(-1)?.command).toBe('problem_dismiss'));
    state.failure = { code: 'io', detail: 'an earlier command failed' };
    const stopping = state.stopReply();
    expect(state.stopping).toBe(true);
    // A second click while the first is under way sends nothing.
    expect(await state.stopReply()).toBe(false);
    expect(await stopping).toBe(true);
    expect(state.stopping).toBe(false);
    // As after any command that worked, the last failure goes.
    expect(state.failure).toBeNull();
    expect(state.chat.turn).toBeNull();
    expect(state.chat.messages.at(-1)?.state).toBe('stopped');
    // That command is still under way: the stop did not wait for it.
    expect(state.pending).toBe(1);
    const sent = core.calls.map((c) => c.command);
    expect(sent.filter((c) => c === 'chat_stop')).toHaveLength(1);
    expect(sent.indexOf('problem_dismiss')).toBeLessThan(sent.indexOf('chat_stop'));
    expect(await waiting).toBe(true);
    expect(state.pending).toBe(0);
  });

  it('says how far a message is until the core has taken it (NF-05)', async () => {
    const core = createMockCore(undefined, undefined, undefined, 'Mock model');
    const state = new CoreState(core);
    await state.start();
    await state.run('project_open', { folder: '/projects/gearbox' });
    const letGo = { selection: core.hold('selection_set'), message: core.hold('chat_send') };
    const selecting = state.selectTarget({ part: { part: 'motor_mount' } }, false);
    const sending = state.sendMessage('Design a gearbox.');
    expect(state.telling).toBe('queued');
    letGo.selection();
    await selecting;
    await vi.waitFor(() => expect(core.calls.at(-1)?.command).toBe('chat_send'));
    expect(state.telling).toBe('sent');
    letGo.message();
    await vi.waitFor(() => expect(state.chat.messages).toHaveLength(2));
    expect(state.telling).toBeNull();
    expect(await sending).toBe(true);

    // Two in a row: the end of the first says nothing of the second.
    await vi.waitFor(() => expect(state.chat.turn).toBeNull());
    const first = core.hold('chat_answer');
    const second = core.hold('chat_send');
    const answering = state.answerQuestions([null]);
    const next = state.sendMessage('And the lid?');
    expect(state.telling).toBe('queued');
    first();
    // No questions wait, so the core refuses the answers.
    expect(await answering).toBe(false);
    await vi.waitFor(() => expect(core.calls.at(-1)?.command).toBe('chat_send'));
    expect(state.telling).toBe('sent');
    second();
    expect(await next).toBe(true);
    expect(state.telling).toBeNull();

    // A refused message waits for nothing either.
    await vi.waitFor(() => expect(state.chat.turn).toBeNull());
    core.scriptReply({ pieces: ['Let me think'], end: 'hang' });
    await state.sendMessage('And now?');
    expect(await state.sendMessage('Too early.')).toBe(false);
    expect(state.telling).toBeNull();
  });

  it('shows a failed stop, and the user can stop again', async () => {
    let stops = 0;
    const core: Core = {
      async invoke(command) {
        if (command === 'project_snapshot') return { revision: 0, slices: EMPTY } as never;
        stops += 1;
        if (stops === 1) throw { code: 'io', detail: 'the stop did not arrive' };
        return { revision: 0 } as never;
      },
      mesh: () => Promise.reject(new Error('no meshes here')),
      image: () => Promise.reject(new Error('no images here')),
      listen: () => Promise.resolve(() => {}),
    };
    const state = new CoreState(core);
    await state.start();
    expect(await state.stopReply()).toBe(false);
    expect(state.failure).toEqual({ code: 'io', detail: 'the stop did not arrive' });
    expect(state.stopping).toBe(false);
    expect(state.pending).toBe(0);
    // Stop is not left disabled: the next click goes to the core.
    expect(await state.stopReply()).toBe(true);
    expect(stops).toBe(2);
    expect(state.failure).toBeNull();
  });

  it('opens nothing when the folder picker is cancelled', async () => {
    const core = createMockCore();
    core.slow('project_pick_folder', 20);
    const state = new CoreState(core);
    await state.start();
    const picking = state.pickAndOpen('Choose');
    // The user picks; the core is not busy.
    expect(state.pending).toBe(0);
    expect(await picking).toBe(false);
    expect(core.calls.map((c) => c.command)).toEqual(['project_snapshot', 'project_pick_folder']);
    expect(state.failure).toBeNull();

    core.pickFolder('/projects/gearbox');
    expect(await state.pickAndOpen('Choose')).toBe(true);
    expect(core.calls.at(-1)).toEqual({ command: 'project_open', args: { folder: '/projects/gearbox' } });
  });

  it('sends a hand edit based on the state the commands before it left, and waits for its patch (F-107)', async () => {
    const core = createMockCore();
    const state = new CoreState(core);
    await state.start();
    await state.run('project_open', { folder: '/projects/gearbox' });

    const undo = state.undo();
    const edit = state.edit('set_parameter', { name: 'base_t', value: '5 mm' }, 'Set base_t = 5 mm');
    await undo;
    const result = await edit;
    expect(result?.ok).toBe(true);
    expect(result?.measure).toMatchObject({ value_resolved: 5, used_by: ['motor_mount/base'] });
    // The answer arrives with its patch already applied.
    expect(state.parameters.find((p) => p.name === 'base_t')?.expression).toBe('5 mm');
    expect(state.history.undo[0]).toBe('Set base_t = 5 mm');
    expect(core.calls.find((c) => c.command === 'edit_call')?.args).toMatchObject({ based_on: 1 });
  });

  it('answers a refused edit with the tool error, and a failed command as a failure', async () => {
    const core = createMockCore();
    const state = new CoreState(core);
    await state.start();
    await state.run('project_open', { folder: '/projects/gearbox' });

    const refused = await state.edit('set_parameter', { name: 'base_t', value: '0 mm' }, 'Set base_t = 0 mm');
    expect(refused?.error).toMatchObject({ code: 'INVALID_INPUT', feature: 'base' });
    expect(state.failure).toBeNull();
    expect(state.history.undo).toEqual(['Set plate_h', 'Set base_t']);

    expect(await state.edit('get_model_summary', {}, 'x')).toBeNull();
    expect(state.failure?.code).toBe('not_an_edit');
  });

  it('forgets a refused edit with the last good state, and keeps the answer to one that worked', async () => {
    const state = new CoreState(createMockCore());
    await state.start();
    await state.run('project_open', { folder: '/projects/gearbox' });
    const corners = (radius_mm: number) => state.edit('set_feature', { part: 'motor_mount', id: 'corners', set: { radius_mm } }, 'Corners');

    await corners(30);
    expect(state.answer?.result.error?.code).toBe('KERNEL_FAILED');
    expect(await state.dismissFixes()).toBe(true);
    expect(state.answer).toBeNull();

    await corners(3);
    state.forgetRefusal();
    expect(state.answer?.result.ok).toBe(true);
  });

  it('knows of a click until the core has answered it', async () => {
    const state = new CoreState(createMockCore());
    await state.start();
    await state.run('project_open', { folder: '/projects/gearbox' });
    expect(state.picking).toBeNull();
    const click = state.selectTarget({ part: { part: 'motor_mount' } }, false);
    const under = state.picking;
    expect(under).not.toBeNull();
    // A newer click takes its place, and the first one's answer leaves it there.
    const clear = state.clearSelection();
    const newer = state.picking;
    expect(newer).not.toBe(under);
    await click;
    expect(state.picking).toBe(newer);
    await clear;
    await Promise.resolve();
    expect(state.picking).toBeNull();
  });

  it('selects while a command runs, and sends a message only after the click before it (F-110, NF-05)', async () => {
    const core = createMockCore(undefined, undefined, undefined, 'Mock model');
    const state = new CoreState(core);
    await state.start();
    await state.run('project_open', { folder: '/projects/gearbox' });
    // A command that holds the core, as the assistant's Verify of a whole car.
    const letGo = core.hold('problem_dismiss');
    const waiting = state.dismissLastRun();
    await vi.waitFor(() => expect(core.calls.at(-1)?.command).toBe('problem_dismiss'));
    expect(await state.selectTarget({ part: { part: 'motor_mount' } }, false)).toBe(true);
    expect(state.selectedRefs).toMatchObject([{ part: 'motor_mount' }]);
    expect(await state.clearSelection()).toBe(true);
    expect(state.selectedRefs).toEqual([]);
    expect(state.pending).toBe(1);

    // The message waits for both, so it goes with what was clicked.
    const click = core.hold('selection_set');
    const selecting = state.selectTarget({ part: { part: 'motor_mount' } }, false);
    const sending = state.sendMessage('Make it stiffer.');
    letGo();
    await waiting;
    await vi.waitFor(() => expect(core.calls.at(-1)?.command).toBe('selection_set'));
    click();
    expect(await selecting).toBe(true);
    expect(await sending).toBe(true);
    expect(state.chat.messages[0]?.selection).toMatchObject([{ part: 'motor_mount' }]);
  });

  it('keeps a click after Send out of the message, also while that waits (F-110, F-200)', async () => {
    const core = createMockCore(undefined, undefined, undefined, 'Mock model');
    const state = new CoreState(core);
    await state.start();
    await state.run('project_open', { folder: '/projects/gearbox' });
    await state.selectTarget({ part: { part: 'motor_mount' } }, false);
    const letGo = core.hold('problem_dismiss');
    const waiting = state.dismissLastRun();
    const sending = state.sendMessage('Make it stiffer.');
    const clearing = state.clearSelection();
    await vi.waitFor(() => expect(core.calls.at(-1)?.command).toBe('problem_dismiss'));
    letGo();
    await Promise.all([waiting, sending, clearing]);
    expect(core.calls.slice(-2).map((call) => call.command)).toEqual(['chat_send', 'selection_clear']);
    expect(state.chat.messages[0]?.selection).toMatchObject([{ part: 'motor_mount' }]);
    expect(state.selectedRefs).toEqual([]);

    // An Allow runs the call that waited, which can take a minute.
    const call = core.hold('chat_confirm');
    const allowing = state.confirmCall(true);
    await vi.waitFor(() => expect(core.calls.at(-1)?.command).toBe('chat_confirm'));
    expect(await state.selectTarget({ part: { part: 'motor_mount' } }, false)).toBe(true);
    expect(state.telling).toBe('sent');
    call();
    await allowing;
  });

  it('exports a part, keeps the answer until the model changes, and shows a failed command', async () => {
    const mock = createMockCore();
    // Every command waits for `gate`, as an export waits for the worker.
    let gate = Promise.resolve();
    const core: Core = { ...mock, invoke: (command, ...args) => gate.then(() => mock.invoke(command, ...args)) };
    const state = new CoreState(core);
    await state.start();
    await state.exportPart('motor_mount', 'stl', 'Export');
    expect(state.failure?.code).toBe('no_project');
    await state.run('project_open', { folder: '/projects/gearbox' });

    let release = () => {};
    gate = new Promise((resolve) => (release = resolve));
    const sent = state.exportPart('motor_mount', 'stl', 'Export');
    await vi.waitFor(() => expect(state.exporting).toBe('motor_mount'));
    expect(state.exported).toBeNull();
    release();
    await sent;
    expect(state.exporting).toBeNull();
    expect(state.failure).toBeNull();
    expect(state.exported).toMatchObject({ part: 'motor_mount', result: { ok: true } });
    // A refusal is the tool's answer, not a failed command.
    await state.exportPart('wing', 'stl', 'Export');
    expect(state.exported).toMatchObject({ part: 'wing', result: { ok: false, error: { field: 'part' } } });
    expect(state.failure).toBeNull();

    await state.undo();
    expect(state.exported).toBeNull();
  });

  it('previews an edit without changing anything, and keeps a failed preview quiet', async () => {
    const core = createMockCore();
    const state = new CoreState(core);
    await state.start();
    await state.run('project_open', { folder: '/projects/gearbox' });
    const revision = state.revision;

    const shown = await state.preview('set_parameter', { name: 'base_t', value: '6 mm' });
    expect(shown?.measure).toMatchObject({ value_resolved: 6 });
    expect(state.parameters.find((p) => p.name === 'base_t')?.expression).toBe('4 mm');
    expect(state.revision).toBe(revision);

    expect(await state.preview('get_model_summary', {})).toBeNull();
    expect(state.failure).toBeNull();
    expect(state.pending).toBe(0);
  });
  it('shows the pieces of a reply in order, and after a missed one waits for its end (F-309)', () => {
    const state = new CoreState(scriptedCore([]).core);
    const reply = {
      id: 7,
      role: 'assistant' as const,
      text: 'The ',
      images: [],
      selection: [],
      state: 'streaming' as const,
      error: null,
      calls: [],
      answers: [],
      approval: null,
      verdict: null,
      limit: null,
      thought: false,
      looked: [],
      taken_back: false,
      retry: null,
      model: 'm',
      by: null,
      stage: null,
      asks_stages: false, facts: null, goes_on: null,
    };
    const abilities = { images: true, tools: true, thinking: true };
    state.apply({ base: 0, revision: 1, set: { chat: { ...emptyChat('m', abilities), messages: [reply], turn: 7 } } });
    // F-302: a thinking piece says the model reasons; text ends it.
    expect(state.thinkingOf(state.chat.messages[0]!)).toBe(false);
    state.piece({ turn: 7, seq: 0, text: '', thinking: true });
    expect(state.thinkingOf(state.chat.messages[0]!)).toBe(true);
    state.piece({ turn: 7, seq: 1, text: 'plate ', thinking: false });
    expect(state.thinkingOf(state.chat.messages[0]!)).toBe(false);
    state.piece({ turn: 7, seq: 2, text: 'is 4 mm.', thinking: false });
    expect(state.textOf(state.chat.messages[0]!)).toBe('The plate is 4 mm.');
    // A piece that comes twice changes nothing.
    state.piece({ turn: 7, seq: 2, text: 'again', thinking: false });
    expect(state.textOf(state.chat.messages[0]!)).toBe('The plate is 4 mm.');
    // A missed piece: the reply shows what the slice holds until it ends,
    // and still says when the model reasons again.
    state.piece({ turn: 7, seq: 4, text: ' Later.', thinking: false });
    expect(state.textOf(state.chat.messages[0]!)).toBe('The ');
    state.piece({ turn: 7, seq: 5, text: '', thinking: true });
    expect(state.thinkingOf(state.chat.messages[0]!)).toBe(true);
    // Its calls run once it has all been said (F-202).
    expect(state.runningOf(state.chat.messages[0]!)).toEqual([]);
    state.piece({ turn: 7, seq: 6, text: '', thinking: false, tools: ['split_part'] });
    expect(state.thinkingOf(state.chat.messages[0]!)).toBe(false);
    expect(state.runningOf(state.chat.messages[0]!)).toEqual(['split_part']);
    const ended = { ...reply, text: 'The plate is 4 mm. Done. Later.', state: 'done' as const };
    state.apply({ base: 1, revision: 2, set: { chat: { ...emptyChat('m', abilities), messages: [ended] } } });
    expect(state.thinkingOf(state.chat.messages[0]!)).toBe(false);
    expect(state.runningOf(state.chat.messages[0]!)).toEqual([]);
    expect(state.textOf(state.chat.messages[0]!)).toBe('The plate is 4 mm. Done. Later.');
    // The next reply starts afresh with its first piece; one that starts
    // late waits for its end.
    state.piece({ turn: 9, seq: 2, text: 'x', thinking: false });
    expect(state.streamed).toEqual({ turn: 9, seq: 0, text: '', gap: true, thinking: false });
  });

  it('refuses a number JSON cannot carry before it reaches the core (F-302)', async () => {
    const { core, asked } = scriptedCore([{ revision: 0, slices: EMPTY }]);
    const state = new CoreState(core);
    await state.start();
    // NaN would arrive as null, which means back to detection.
    expect(await state.setCapability('openai_compatible', 'context_tokens', Number.NaN)).toBe(false);
    expect(state.failure).toEqual({ code: 'model_invalid', detail: '"context_tokens" is a number of tokens, 1 or more' });
    expect(asked).toEqual(['project_snapshot']);
  });

  it('adds a material and answers its id once the window shows it (F-502)', async () => {
    const core = createMockCore();
    const state = new CoreState(core);
    await state.start();
    // The library opens: its patch brings the materials.
    core.closeLibrary(null);
    await expect.poll(() => state.materials.editable).toBe(true);
    expect(state.materials.materials.map((m) => m.id)).toEqual(['pla', 'petg', 'asa', 'abs', 'pa', 'pa-cf', 'tpu']);
    const id = await state.addMaterial('pla', 'PLA (copy)');
    expect(id).toBe('user-pla-copy');
    expect(state.materials.materials.at(-1)).toMatchObject({ id, origin: 'added', values: { name: 'PLA (copy)' } });
    // A refusal answers null and shows the core's reason.
    expect(await state.addMaterial('nylon', 'x')).toBeNull();
    expect(state.failure?.code).toBe('material_unknown');
    expect(await state.removeMaterial(id!)).toBe(true);
    expect(state.materials.materials).toHaveLength(7);
  });

  it('keeps the source of a value only while it is the published one (F-502)', async () => {
    const core = createMockCore();
    const state = new CoreState(core);
    await state.start();
    core.closeLibrary(null);
    await expect.poll(() => state.materials.editable).toBe(true);
    const pla = state.materials.materials[0]!;
    const values = { ...pla.values!, density_g_per_cm3: 1.3 };
    expect(await state.saveMaterial('pla', values)).toBe(true);
    expect(state.materials.materials[0]).toMatchObject({ origin: 'edited', sources: { density: [] } });
    expect(state.materials.materials[0]!.sources!.strength).toEqual(pla.sources!.strength);
    // The published value again: its source is back, and the edit is gone.
    expect(await state.saveMaterial('pla', pla.values!)).toBe(true);
    expect(state.materials.materials[0]).toEqual(pla);
  });

  it('restores a built-in material whose own values are saved again, whatever their sources (F-502)', async () => {
    const core = createMockCore();
    const state = new CoreState(core);
    await state.start();
    core.closeLibrary(null);
    await expect.poll(() => state.materials.editable).toBe(true);
    // ABS cites three sources, Prusa's shrinkage among them.
    for (const id of ['pla', 'petg', 'asa', 'abs', 'pa', 'pa-cf', 'tpu']) {
      const before = state.materials.materials.find((m) => m.id === id)!;
      expect(await state.saveMaterial(id, { ...before.values!, min_wall_perimeters: 3 })).toBe(true);
      expect(state.materials.materials.find((m) => m.id === id)?.origin).toBe('edited');
      expect(await state.saveMaterial(id, before.values!)).toBe(true);
      expect(state.materials.materials.find((m) => m.id === id)).toEqual(before);
    }
  });
});

describe('the problem report (F-121)', () => {
  const window = { language: 'en', width: 1440, height: 900, scale: 1, graphics: '' };

  it('comes while another command hangs, and leaves the notice of a failure alone', async () => {
    const core = createMockCore();
    const state = new CoreState(core);
    await state.start();
    await state.run('edit_undo', { based_on: 0 });
    expect(state.failure?.code).toBe('no_project');
    const release = core.hold('models_detect');
    const hangs = state.run('models_detect', { provider: null, again: false });
    expect(await state.problemReport(window)).toMatchObject({ project: null, keys_checked: true });
    expect(await state.saveProblemReport('Save', 'Zip file', false)).toEqual({ bytes: 5120 });
    expect(await state.showProblemReport()).toBeNull();
    expect(state.failure?.code).toBe('no_project');
    release();
    await hangs;
  });

  it('says why it cannot be saved, and nothing when the user cancels', async () => {
    const core = createMockCore();
    const state = new CoreState(core);
    await state.start();
    expect(await state.saveProblemReport('Save', 'Zip file', false)).toMatchObject({ code: 'no_report' });
    expect(await state.showProblemReport()).toMatchObject({ code: 'no_report' });
    await state.problemReport(window);
    core.saveReportAs(null);
    expect(await state.saveProblemReport('Save', 'Zip file', true)).toBeNull();
    expect(state.failure).toBeNull();
  });

  it('is offered after a run that did not end as it should, until the user closes the note', async () => {
    const core = createMockCore();
    core.startAfter({ started: '2026-12-23T10:00:00Z', crashed: true });
    const state = new CoreState(core);
    await state.start();
    expect(state.lastRun).toEqual({ started: '2026-12-23T10:00:00Z', crashed: true });
    expect(await state.dismissLastRun()).toBe(true);
    expect(state.lastRun).toBeNull();
  });
});
