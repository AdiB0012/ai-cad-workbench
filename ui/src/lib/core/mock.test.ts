import { describe, expect, it } from 'vitest';
import { parseMesh } from '../viewport/mesh';
import { MOCK_APP_INFO, createMockCore, defaultModels } from './mock';
import type { CommandName, Patch } from './types';

describe('mocked core', () => {
  it('answers app_info and records the call', async () => {
    const core = createMockCore();
    await expect(core.invoke('app_info')).resolves.toEqual(MOCK_APP_INFO);
    expect(core.calls).toEqual([{ command: 'app_info', args: {} }]);
  });

  it('keeps the first ready time, like the core', async () => {
    let clock = 812.4;
    const core = createMockCore(undefined, () => clock);
    await expect(core.invoke('ui_ready')).resolves.toBe(812);
    clock = 2000;
    await expect(core.invoke('ui_ready')).resolves.toBe(812);
    await expect(core.invoke('app_info')).resolves.toMatchObject({ start_ms: 812 });
  });

  it('refuses a command it does not know', async () => {
    const core = createMockCore();
    await expect(core.invoke('delete_everything' as CommandName)).rejects.toThrow('not found');
  });

  it('sends a patch for each change, like the core', async () => {
    const core = createMockCore();
    const patches: Patch[] = [];
    await core.listen('state:patch', (patch) => patches.push(patch));

    await expect(core.invoke('project_open', { folder: '/projects/gearbox' })).resolves.toEqual({ revision: 1 });
    // The patch comes after the answer.
    expect(patches).toEqual([]);
    await expect(core.invoke('project_open', { folder: '/projects/gearbox' })).resolves.toEqual({ revision: 1 });
    await expect(core.invoke('edit_undo', { based_on: 0 })).resolves.toEqual({ revision: 2 });
    await expect.poll(() => patches.length).toBe(2);
    expect(patches.map((p) => [p.base, p.revision])).toEqual([
      [0, 1],
      [1, 2],
    ]);
    // The first patch also says the library is open, as the core's first
    // one does at start (F-400, F-500, F-502), and gives each part's checks (F-504)
    // and what their rebuild took (NF-02).
    expect(Object.keys(patches[0]?.set ?? {}).sort()).toEqual([
      'analysis',
      'balance',
      'benchmark',
      'build_plates',
      'checks',
      'components',
      'history',
      'materials',
      'meshes',
      'parameters',
      'parts',
      'plates',
      'printers',
      'project',
      'rebuild',
      'recent',
      'shopping',
      'slicing',
      'targets',
    ]);
    // Undoing `Set plate_h` puts back the parameter it changed.
    expect(Object.keys(patches[1]?.set ?? {}).sort()).toEqual(['history', 'parameters', 'project']);
    expect(patches[1]?.set.parameters?.find((p) => p.name === 'plate_h')?.expression).toBe('base_t * 10');
    await expect(core.invoke('project_snapshot')).resolves.toMatchObject({ revision: 2 });
  });

  it('picks a model as the core does, and keeps the conversation (F-300, UC-08)', async () => {
    const core = createMockCore();
    await expect(core.invoke('project_snapshot')).resolves.toMatchObject({
      slices: { models: defaultModels(), chat: { model: null } },
    });
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    await core.invoke('model_set', {
      provider: 'openai_compatible',
      model: ' qwen3:8b ',
      base_url: 'http://localhost:11434/v1/',
    });
    await core.invoke('chat_send', { text: 'Hello' });
    await core.invoke('model_set', { provider: 'anthropic', model: 'claude-sonnet-5-5', base_url: null });
    const { slices } = await core.invoke('project_snapshot');
    expect(slices.models).toMatchObject({
      ...defaultModels(),
      provider: 'anthropic',
      anthropic: { model: 'claude-sonnet-5-5' },
      openai_compatible: { base_url: 'http://localhost:11434/v1', model: 'qwen3:8b', local: true, found: [] },
    });
    expect(slices.chat.model).toBe('claude-sonnet-5-5');
    expect(slices.chat.messages[0]).toMatchObject({ role: 'user', text: 'Hello' });
  });

  it('detects what a model can do, and takes values set by hand (F-302)', async () => {
    const core = createMockCore();
    core.detectAs('openai_compatible', 'qwen2.5:7b', { found: { images: false, context_tokens: 32768 }, source: 'ollama' });
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    await core.invoke('model_set', { provider: 'openai_compatible', model: 'qwen2.5:7b', base_url: 'http://localhost:11434/v1' });
    let { slices } = await core.invoke('project_snapshot');
    expect(slices.models.openai_compatible.capabilities).toMatchObject({ model: 'qwen2.5:7b', detected: false });
    expect(slices.chat.abilities.images).toBe(true);
    // Before the first message, the core detects.
    await core.invoke('chat_send', { text: 'Hello' });
    ({ slices } = await core.invoke('project_snapshot'));
    const local = slices.models.openai_compatible.capabilities;
    expect(local?.source).toBe('ollama');
    expect(local?.values.find((v) => v.name === 'images')).toEqual({
      name: 'images',
      value: false,
      origin: 'detected',
      detected: false,
    });
    expect(slices.chat.abilities).toEqual({ images: false, tools: true, thinking: false });
    await expect(core.invoke('chat_attach_image', { title: 'Attach', images: 'Images' })).rejects.toMatchObject({
      code: 'no_image_input',
    });
    // Set by hand, a value wins over detection; what the adapter decides cannot be set.
    await core.invoke('model_set_capability', { provider: 'openai_compatible', name: 'images', value: true });
    ({ slices } = await core.invoke('project_snapshot'));
    expect(slices.chat.abilities.images).toBe(true);
    expect(slices.models.openai_compatible.capabilities?.values[1]?.origin).toBe('set');
    await expect(
      core.invoke('model_set_capability', { provider: 'claude_code', name: 'structured_output', value: true }),
    ).rejects.toMatchObject({ code: 'model_invalid' });
    await expect(
      core.invoke('model_set_capability', { provider: 'openai_compatible', name: 'context_tokens', value: 0 }),
    ).rejects.toMatchObject({ code: 'model_invalid' });
    await core.invoke('model_set_capability', { provider: 'openai_compatible', name: 'images', value: null });
    ({ slices } = await core.invoke('project_snapshot'));
    expect(slices.chat.abilities.images).toBe(false);
    // Claude on the plan calls the app's tools (AD-23), but keeps to no schema (AD-22).
    expect(slices.models.claude_code.capabilities?.values[0]).toMatchObject({ name: 'tools', value: true });
    expect(slices.models.claude_code.capabilities?.values[2]).toMatchObject({
      name: 'structured_output',
      value: false,
      origin: 'fixed',
    });
  });

  it('uses Claude on the plan once Claude Code is found, and says whether it is signed in (F-313)', async () => {
    const core = createMockCore();
    core.setClaudeCode(false, null);
    await core.invoke('claude_code_check');
    await core.invoke('model_set', { provider: 'claude_code', model: 'claude-haiku-5-5', base_url: null });
    let { slices } = await core.invoke('project_snapshot');
    expect(slices.chat.model).toBeNull();
    expect(slices.models.error?.code).toBe('model_setup');
    expect(slices.models.claude_code).toMatchObject({ found: false, model: 'claude-haiku-5-5' });

    core.setClaudeCode(true, false);
    await core.invoke('claude_code_check');
    ({ slices } = await core.invoke('project_snapshot'));
    expect(slices.chat.model).toBe('claude-haiku-5-5');
    expect(slices.models.claude_code).toMatchObject({ found: true, version: '2.1.353 (Claude Code)', signed_in: false });

    // Local-only mode asks no program.
    await core.invoke('privacy_set_local_only', { on: true });
    await core.invoke('claude_code_check');
    ({ slices } = await core.invoke('project_snapshot'));
    expect(slices.models.claude_code).toMatchObject({ version: null, signed_in: null, error: { code: 'local_only' } });
  });

  it('lists the models a local server offers, and says why a server did not answer', async () => {
    const core = createMockCore();
    await core.invoke('models_discover', { base_url: 'http://localhost:11434/v1/' });
    let { slices } = await core.invoke('project_snapshot');
    expect(slices.models.openai_compatible.found).toEqual([
      { base_url: 'http://localhost:11434/v1', models: ['llama3.2:3b', 'qwen3-vl:8b'], total: 2, error: null },
    ]);
    core.serveModels(null);
    await core.invoke('models_discover', { base_url: 'http://localhost:11434/v1' });
    ({ slices } = await core.invoke('project_snapshot'));
    expect(slices.models.openai_compatible.found[0]?.error?.code).toBe('model_unreachable');
    await core.invoke('privacy_set_local_only', { on: true });
    await core.invoke('models_discover', { base_url: 'https://openrouter.ai/api/v1' });
    ({ slices } = await core.invoke('project_snapshot'));
    // Each address keeps its own answer, newest first.
    expect(slices.models.openai_compatible.found.map((f) => f.base_url)).toEqual([
      'https://openrouter.ai/api/v1',
      'http://localhost:11434/v1',
    ]);
    expect(slices.models.openai_compatible.found[0]?.error?.detail).toContain('openrouter.ai is not this computer');
    // The settings did not change.
    expect(slices.models.openai_compatible.base_url).toBe('http://localhost:11434/v1');
  });

  it('takes answers only while questions wait (F-203)', async () => {
    const core = createMockCore();
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    await core.invoke('model_set', { provider: 'anthropic', model: 'claude-opus-5-5', base_url: null });
    await expect(core.invoke('chat_answer', { answers: [] })).rejects.toMatchObject({ code: 'no_questions' });
  });

  it('takes an approval only while a plan waits, and a decision only while a change waits (F-204)', async () => {
    const core = createMockCore();
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    await core.invoke('model_set', { provider: 'anthropic', model: 'claude-opus-5-5', base_url: null });
    await expect(core.invoke('chat_approve', { plan: 1, edited: null })).rejects.toMatchObject({ code: 'no_plan' });
    await expect(core.invoke('chat_accept', { label: 'Assistant' })).rejects.toMatchObject({ code: 'no_review' });
    await expect(core.invoke('chat_reject')).rejects.toMatchObject({ code: 'no_review' });
    await expect(core.invoke('chat_correct', { plan: 1, check: 'thick', yes: true })).rejects.toMatchObject({ code: 'no_review' });
  });

  it('shows a waiting build as a preview with its ghost, which Accept and Reject take away (F-205)', async () => {
    const core = createMockCore(undefined, undefined, undefined, 'Mock model');
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    const ok = (tool: string, input: unknown) => ({ id: tool, tool, input, state: 'ok' as const, code: null, detail: null });
    const plan = {
      steps: ['Make the base 6 mm thick'],
      assertions: [{ id: 'thick', kind: 'size', part: 'motor_mount', axis: 'Z', min_mm: 5.9, max_mm: 6.1 }],
    };
    const build = async () => {
      core.scriptReply({ pieces: ['Plan.'], calls: [ok('submit_plan', plan)] });
      core.scriptReply({ pieces: ['Building.'], calls: [ok('set_parameter', { name: 'base_t', value: '6 mm' })] });
      core.scriptReply({ pieces: ['Built.'] });
      await core.invoke('chat_send', { text: 'Thicker.' });
      await expect.poll(async () => (await core.invoke('project_snapshot')).slices.chat.waiting).toBe('approval');
      const { slices } = await core.invoke('project_snapshot');
      await core.invoke('chat_approve', { plan: slices.chat.plans.at(-1)!.reply, edited: null });
      await expect.poll(async () => (await core.invoke('project_snapshot')).slices.chat.waiting).toBe('review');
      return (await core.invoke('project_snapshot')).slices;
    };

    const slices = await build();
    const preview = slices.preview!;
    expect(preview.parameters.map((p) => [p.name, p.before?.value, p.after?.value])).toEqual([
      ['base_t', '4.00 mm', '6.00 mm'],
      ['plate_h', '48.00 mm', '72.00 mm'],
    ]);
    expect(preview.parts).toHaveLength(1);
    expect(preview.parts[0]).toMatchObject({ part: 'motor_mount', change: 'changed', features: [] });
    expect(preview.parts[0]?.before?.size_mm[2]).toBe(4);
    expect(preview.parts[0]?.after?.size_mm[2]).toBe(6);
    // The ghost: the staged motor mount alone; the model still shows 4 mm.
    expect(preview.meshes.map((m) => m.part)).toEqual(['motor_mount']);
    const saved = slices.meshes.find((m) => m.part === 'motor_mount')!;
    expect(preview.meshes[0]?.bodies[0]?.handle).not.toBe(saved.bodies[0]?.handle);
    expect(slices.parameters.find((p) => p.name === 'base_t')?.value).toBe('4.00 mm');
    await expect(core.mesh(preview.meshes[0]!.bodies[0]!.handle)).resolves.toBeInstanceOf(ArrayBuffer);

    await core.invoke('chat_accept', { label: 'Assistant: thicker' });
    const accepted = (await core.invoke('project_snapshot')).slices;
    expect(accepted.preview).toBeNull();
    expect(accepted.meshes.find((m) => m.part === 'motor_mount')?.bodies[0]?.handle).toBe(
      preview.meshes[0]?.bodies[0]?.handle,
    );

    await build();
    await core.invoke('chat_reject');
    const rejected = (await core.invoke('project_snapshot')).slices;
    expect(rejected.preview).toBeNull();
    expect(rejected.parameters.find((p) => p.name === 'base_t')?.value).toBe('6.00 mm');
  });

  it('pauses the turn at a call that needs a click, and goes on once the user decides (F-209, NF-12)', async () => {
    const core = createMockCore(undefined, undefined, undefined, 'Mock model');
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    const ok = (id: string, tool: string, input: unknown) => ({ id, tool, input, state: 'ok' as const, code: null, detail: null });
    const chat = async () => (await core.invoke('project_snapshot')).slices.chat;
    const script = () =>
      core.scriptReply({
        pieces: ['Exporting.'],
        calls: [ok('c1', 'get_model_summary', {}), ok('c2', 'export', { part: 'motor_mount', format: 'step' })],
        confirm: { call: 'c2', why: 'after_outside_text' },
      });
    script();
    core.scriptReply({ pieces: ['Exported.'] });
    await core.invoke('chat_send', { text: 'Export it.' });
    await expect.poll(async () => (await chat()).waiting).toBe('confirmation');
    let waiting = await chat();
    expect(waiting.turn).toBeNull();
    expect(waiting.confirming).toEqual({
      reply: 2,
      id: 'c2',
      tool: 'export',
      input: { part: 'motor_mount', format: 'step' },
      why: 'after_outside_text',
      targets: [],
    });
    expect(waiting.messages[1]?.calls.map((c) => c.tool)).toEqual(['get_model_summary']);
    await expect(core.invoke('chat_send', { text: 'Hm?' })).rejects.toMatchObject({ code: 'confirmation_waiting' });

    // Declined: the call does not run, and the turn goes on.
    await core.invoke('chat_confirm', { allow: false });
    waiting = await chat();
    expect(waiting.confirming).toBeNull();
    expect(waiting.messages[1]?.calls[1]).toMatchObject({ tool: 'export', state: 'not_run' });
    await expect.poll(async () => (await chat()).messages[2]?.text).toBe('Exported.');
    await expect(core.invoke('chat_confirm', { allow: true })).rejects.toMatchObject({ code: 'no_confirmation' });

    // A stop while the call waits ends the turn; nothing of it runs.
    script();
    await core.invoke('chat_send', { text: 'Again.' });
    await expect.poll(async () => (await chat()).waiting).toBe('confirmation');
    await core.invoke('chat_stop');
    const stopped = await chat();
    expect(stopped.waiting).toBeNull();
    expect(stopped.messages.at(-1)).toMatchObject({ state: 'stopped' });
    expect(stopped.messages.at(-1)?.calls.map((c) => c.state)).toEqual(['ok', 'not_run']);
  });

  it('ends a turn at its limit with a message, and keeps the limits the user sets (F-209)', async () => {
    const core = createMockCore(undefined, undefined, undefined, 'Mock model');
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    const chat = async () => (await core.invoke('project_snapshot')).slices.chat;
    expect((await chat()).limits).toEqual({ tool_calls: 50, minutes: 15, tokens: 1_000_000, cost_usd: 2 });
    await expect(
      core.invoke('limits_set', { limits: { tool_calls: 0, minutes: 15, tokens: 1_000_000, cost_usd: 2 } }),
    ).rejects.toMatchObject({ code: 'limits_invalid' });
    await expect(
      core.invoke('limits_set', { limits: { tool_calls: 5, minutes: 1.5, tokens: 1_000_000, cost_usd: 2 } }),
    ).rejects.toMatchObject({ code: 'limits_invalid' });
    const limits = { tool_calls: 5, minutes: 2, tokens: 20_000, cost_usd: 0.25 };
    await core.invoke('limits_set', { limits });
    expect((await chat()).limits).toEqual(limits);

    core.scriptReply({ pieces: ['Thinking.'], limit: { limit: 'tokens', allowed: 20_000, used: 20_400 } });
    await core.invoke('chat_send', { text: 'Think.' });
    await expect.poll(async () => (await chat()).messages[1]?.state).toBe('limit');
    const ended = await chat();
    expect(ended.turn).toBeNull();
    expect(ended.messages[1]?.limit).toEqual({ limit: 'tokens', allowed: 20_000, used: 20_400 });
    // A new project keeps the limits.
    await core.invoke('project_close');
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    expect((await chat()).limits).toEqual(limits);
  });

  it('counts what replies cost, and stops a turn at its provider\'s budget (F-305)', async () => {
    const core = createMockCore(undefined, undefined, undefined, 'Mock model');
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    await core.invoke('model_set', { provider: 'anthropic', model: 'claude-sonnet-5-5', base_url: null });
    const slices = async () => (await core.invoke('project_snapshot')).slices;
    const anthropic = async () => (await slices()).costs.providers[1];
    expect((await anthropic())?.price).toMatchObject({ state: 'built_in', input_usd_per_mtok: 2, output_usd_per_mtok: 10 });
    await expect(core.invoke('budget_set', { provider: 'anthropic', usd: 0 })).rejects.toMatchObject({
      code: 'budget_invalid',
    });
    await expect(core.invoke('budget_set', { provider: 'claude_code', usd: 5 })).rejects.toMatchObject({
      code: 'budget_invalid',
    });
    await core.invoke('budget_set', { provider: 'anthropic', usd: 1 });

    const call = { id: 'c1', tool: 'measure', input: {}, state: 'ok', code: null, detail: null } as const;
    // $0.85, then $0.20: the budget warns first, then stops the turn.
    core.scriptReply({ pieces: ['Measuring.'], calls: [call], usage: { input_tokens: 25_000, output_tokens: 80_000 } });
    core.scriptReply({ pieces: ['Again.'], calls: [call], usage: { input_tokens: 50_000, output_tokens: 10_000 } });
    await core.invoke('chat_send', { text: 'Measure.' });
    await expect.poll(async () => (await anthropic())?.budget?.state).toBe('near');
    expect((await slices()).chat.turn).not.toBeNull();
    await expect.poll(async () => (await slices()).chat.messages[2]?.state).toBe('limit');
    const { chat, costs } = await slices();
    expect(chat.turn).toBeNull();
    expect(chat.messages[2]?.limit).toMatchObject({ limit: 'budget', allowed: 1 });
    expect(chat.session).toMatchObject({ tokens: 165_000, unpriced_tokens: 0 });
    expect(chat.session.cost_usd).toBeCloseTo(1.05);
    expect(costs.project.cost_usd).toBeCloseTo(1.05);

    // The next message starts no turn, and is not added, until there is budget again.
    await expect(core.invoke('chat_send', { text: 'Go on.' })).rejects.toMatchObject({ code: 'budget_reached' });
    expect((await slices()).chat.messages).toHaveLength(3);
    // A model that costs nothing is not held.
    await core.invoke('model_set', { provider: 'claude_code', model: 'claude-sonnet-5-5', base_url: null });
    await core.invoke('chat_send', { text: 'Go on.' });
    await expect.poll(async () => (await slices()).chat.turn).toBeNull();
    // A conversation keeps its cost when its project opens again (D-11),
    // and a new one starts at nothing: the project's cost goes on.
    const spent = (await slices()).chat.session.tokens;
    expect(spent).toBeGreaterThanOrEqual(165_000);
    await core.invoke('project_close');
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    expect((await slices()).chat.session.tokens).toBe(spent);
    await core.invoke('chat_new', { drop_unsaved: false });
    expect((await slices()).chat.session.tokens).toBe(0);
    expect((await slices()).costs.project.cost_usd).toBeCloseTo(1.05);
  });

  it('keeps the conversations of a project, and goes back to an earlier one (D-11)', async () => {
    const core = createMockCore();
    const slices = async () => (await core.invoke('project_snapshot')).slices;
    const ask = async (text: string) => {
      await core.invoke('chat_send', { text });
      await expect.poll(async () => (await slices()).chat.turn).toBeNull();
    };
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    await core.invoke('model_set', { provider: 'claude_code', model: 'claude-sonnet-5-5', base_url: null });
    expect((await slices()).chats).toEqual({ items: [], current: null, save_error: null, foreign: false });
    // An empty conversation is not listed, and starting a new one changes nothing.
    await core.invoke('chat_new', { drop_unsaved: false });
    expect((await slices()).chats.items).toEqual([]);

    await ask('How thick is the base?');
    const first = (await slices()).chats.current;
    await core.invoke('chat_new', { drop_unsaved: false });
    expect((await slices()).chat.messages).toEqual([]);
    expect((await slices()).chats.current).toBeNull();
    await ask('Why is that hole 4.4 mm?');
    expect((await slices()).chats.items.map((c) => c.first)).toEqual(['Why is that hole 4.4 mm?', 'How thick is the base?']);

    await core.invoke('chat_open', { id: first!, drop_unsaved: false });
    expect((await slices()).chat.messages[0]?.text).toBe('How thick is the base?');
    expect((await slices()).chats.current).toBe(first);
    // Reading one does not move it in the list; going on with it does.
    expect((await slices()).chats.items[1]?.id).toBe(first);
    await ask('And the lid?');
    expect((await slices()).chats.items[0]?.id).toBe(first);
    expect((await slices()).chat.messages).toHaveLength(4);

    // Another project has its own, and the first shows the last used again.
    await core.invoke('project_open', { folder: '/projects/hinges' });
    expect((await slices()).chat.messages).toEqual([]);
    expect((await slices()).chats.items).toEqual([]);
    await expect(core.invoke('chat_open', { id: first!, drop_unsaved: false })).rejects.toMatchObject({ code: 'no_chat' });
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    expect((await slices()).chat.messages).toHaveLength(4);

    // While its file cannot be written, leaving it takes the user's word.
    core.failChatSaves('the disk is full');
    const refused = { code: 'chat_unsaved', detail: 'the disk is full' };
    await expect(core.invoke('chat_new', { drop_unsaved: false })).rejects.toMatchObject(refused);
    core.failChatSaves(null);

    // One that cannot be read stays listed, and the project opens with an empty one.
    core.breakChat(first!, 'line 2 is not a step');
    await expect(core.invoke('chat_open', { id: first!, drop_unsaved: false })).resolves.toBeDefined();
    await core.invoke('project_close');
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    expect((await slices()).chat.messages).toEqual([]);
    expect((await slices()).chats.items[0]).toMatchObject({ id: first, error: 'line 2 is not a step' });
    await expect(core.invoke('chat_open', { id: first!, drop_unsaved: false })).rejects.toMatchObject({ code: 'chat_unreadable' });
  });

  it('keeps the conversation while the assistant works or waits for a decision (D-11)', async () => {
    const core = createMockCore();
    const slices = async () => (await core.invoke('project_snapshot')).slices;
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    await core.invoke('model_set', { provider: 'claude_code', model: 'claude-sonnet-5-5', base_url: null });
    core.scriptReply({ pieces: ['Thinking'], end: 'hang' });
    await core.invoke('chat_send', { text: 'Hello' });
    await expect(core.invoke('chat_new', { drop_unsaved: false })).rejects.toMatchObject({ code: 'turn_running' });
    // The project closes in the middle of the reply: at most that reply is lost.
    await core.invoke('project_close');
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    const { chat } = await slices();
    expect(chat.turn).toBeNull();
    expect(chat.messages.map((m) => m.state)).toEqual(['done', 'interrupted']);
    await core.invoke('chat_new', { drop_unsaved: false });
    expect((await slices()).chat.messages).toEqual([]);
  });

  it('counts a model without a known price in tokens, until the user sets one (F-305)', async () => {
    const core = createMockCore(undefined, undefined, undefined, 'Mock model');
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    await core.invoke('model_set', { provider: 'openai_compatible', model: 'big', base_url: 'https://models.example/v1' });
    const slices = async () => (await core.invoke('project_snapshot')).slices;
    const reply = async () => {
      core.scriptReply({ pieces: ['Ok.'], usage: { input_tokens: 600_000, output_tokens: 250_000 } });
      await core.invoke('chat_send', { text: 'Hi.' });
      await expect.poll(async () => (await slices()).chat.turn).toBeNull();
    };
    expect((await slices()).chat.priced).toBe(false);
    await reply();
    expect((await slices()).chat.session).toEqual({ tokens: 850_000, cost_usd: 0, unpriced_tokens: 850_000 });

    const price = { input_usd_per_mtok: 1, output_usd_per_mtok: 2 };
    await expect(
      core.invoke('price_set', { provider: 'openai_compatible', model: 'big', price: { ...price, input_usd_per_mtok: -1 } }),
    ).rejects.toMatchObject({ code: 'price_invalid' });
    await core.invoke('price_set', { provider: 'openai_compatible', model: 'big', price });
    expect((await slices()).chat.priced).toBe(true);
    await reply();
    const { chat, costs } = await slices();
    expect(chat.session).toEqual({ tokens: 1_700_000, cost_usd: 1.1, unpriced_tokens: 850_000 });
    expect(chat.spent).toEqual({ tokens: 850_000, cost_usd: 1.1 });
    // A turn that has ended warns about nothing.
    expect(chat.nearing).toEqual([]);
    expect(costs.providers[2]?.price.state).toBe('set');
    await core.invoke('price_set', { provider: 'openai_compatible', model: 'big', price: null });
    expect((await slices()).costs.providers[2]?.price.state).toBe('unknown');

    // A used-up budget holds a model of unknown price, but not one the user set to zero.
    await core.invoke('budget_set', { provider: 'openai_compatible', usd: 1 });
    await expect(core.invoke('chat_send', { text: 'Hi.' })).rejects.toMatchObject({ code: 'budget_reached' });
    const free = { input_usd_per_mtok: 0, output_usd_per_mtok: 0 };
    await core.invoke('price_set', { provider: 'openai_compatible', model: 'big', price: free });
    await reply();
    expect((await slices()).chat.messages).toHaveLength(6);
  });

  it('refuses a model pick that cannot work, and changes nothing', async () => {
    const core = createMockCore();
    const refused = [
      { provider: 'ollama', model: 'qwen3:8b', base_url: null },
      { provider: 'anthropic', model: 'claude opus', base_url: null },
      { provider: 'anthropic', model: ' ', base_url: null },
      { provider: 'claude_code', model: '--help', base_url: null },
      { provider: 'openai_compatible', model: 'qwen3:8b', base_url: null },
      { provider: 'openai_compatible', model: 'qwen3:8b', base_url: 'localhost:11434' },
      { provider: 'openai_compatible', model: 'qwen3:8b', base_url: 'http://localhost:11434/v1?x=1' },
    ] as const;
    for (const args of refused) {
      await expect(core.invoke('model_set', args as never), JSON.stringify(args)).rejects.toMatchObject({
        code: 'model_invalid',
      });
    }
    await expect(core.invoke('project_snapshot')).resolves.toMatchObject({
      slices: { models: defaultModels(), chat: { model: null } },
    });
  });

  it('refuses a step on an older model, as the core does', async () => {
    const core = createMockCore();
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    await expect(core.invoke('edit_undo', { based_on: 3 })).rejects.toMatchObject({ code: 'stale' });
    await expect(core.invoke('edit_redo', { based_on: 0 })).rejects.toMatchObject({ code: 'nothing_to_redo' });
  });

  it('can lose patches, so the UI meets a gap', async () => {
    const core = createMockCore();
    const patches: Patch[] = [];
    await core.listen('state:patch', (patch) => patches.push(patch));
    core.dropPatches(1);
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    await core.invoke('project_close');
    await expect.poll(() => patches.map((p) => p.base)).toEqual([1]);
  });

  it('holds a crashed project until the user answers', async () => {
    const core = createMockCore();
    await core.invoke('project_open', { folder: '/projects/crashed' });
    const { slices } = await core.invoke('project_snapshot');
    expect(slices.project).toBeNull();
    expect(slices.recovery).toMatchObject({ name: 'crashed', edits: ['Set base_t', 'Set plate_h'] });
    await expect(core.invoke('edit_undo', { based_on: 0 })).rejects.toMatchObject({ code: 'recovery_waiting' });

    await core.invoke('project_recover', { restore: false });
    const after = await core.invoke('project_snapshot');
    expect(after.slices.recovery).toBeNull();
    expect(after.slices.history.undo).toEqual([]);
  });

  it('makes a project only in a new folder', async () => {
    const core = createMockCore();
    await expect(core.invoke('project_create', { folder: '/projects/gearbox' })).rejects.toMatchObject({
      code: 'not_empty',
    });
    await core.invoke('project_create', { folder: '/projects/chassis' });
    const { slices } = await core.invoke('project_snapshot');
    expect(slices.project).toMatchObject({ name: 'chassis', saved: true });
    expect(slices.parts).toEqual([]);
  });

  it('answers a hand edit with its measurements, and undoes it in one step', async () => {
    const core = createMockCore();
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    const edit = { tool: 'set_parameter', input: { name: 'base_t', value: '5 mm' }, label: 'Set base_t = 5 mm' };

    const preview = await core.invoke('edit_preview', { tool: edit.tool, input: edit.input, based_on: 0 });
    expect(preview).toMatchObject({ ok: true, measure: { value_resolved: 5, unit: 'mm', used_by: ['motor_mount/base'] } });
    expect((await core.invoke('project_snapshot')).slices.history.undo).toHaveLength(2);

    const edited = await core.invoke('edit_call', { ...edit, based_on: 0 });
    expect(edited.result.ok).toBe(true);
    const { slices } = await core.invoke('project_snapshot');
    expect(slices.history.undo[0]).toBe('Set base_t = 5 mm');
    expect(slices.project?.revision).toBe(1);
    // plate_h follows base_t.
    expect(slices.parameters.find((p) => p.name === 'plate_h')?.value).toBe('60.00 mm');

    await core.invoke('edit_undo', { based_on: 1 });
    const undone = (await core.invoke('project_snapshot')).slices;
    expect(undone.parameters.find((p) => p.name === 'base_t')?.expression).toBe('4 mm');
    expect(undone.parameters.find((p) => p.name === 'plate_h')?.value).toBe('48.00 mm');
  });

  it('refuses an edit the way the tool does, and changes nothing', async () => {
    const core = createMockCore();
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    const zero = await core.invoke('edit_call', {
      tool: 'set_parameter',
      input: { name: 'base_t', value: '0 mm' },
      label: 'Set base_t = 0 mm',
      based_on: 0,
    });
    expect(zero.result.error).toMatchObject({ code: 'INVALID_INPUT', part: 'motor_mount', feature: 'base' });
    // A value that can be none has no fixes, so the window shows no card (F-107).
    expect((await core.invoke('project_snapshot')).slices.fixes).toBeNull();
    const loft = await core.invoke('edit_preview', {
      tool: 'set_feature',
      input: { part: 'spur_gear', id: 'hub', set: { ruled: true } },
      based_on: 0,
    });
    expect(loft.error).toMatchObject({ code: 'INVALID_INPUT', field: 'set' });
    expect((await core.invoke('project_snapshot')).slices.history.undo).toEqual(['Set plate_h', 'Set base_t']);
    await expect(
      core.invoke('edit_call', { tool: 'get_model_summary', input: {}, label: 'x', based_on: 0 }),
    ).rejects.toMatchObject({ code: 'not_an_edit' });
    await expect(
      core.invoke('edit_preview', { tool: 'set_feature', input: {}, based_on: 4 }),
    ).rejects.toMatchObject({ code: 'stale' });
  });

  it('reads a number without a unit in the unit the parameter has (F-107)', async () => {
    const core = createMockCore();
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    const set = async (value: string) => {
      const based_on = (await core.invoke('project_snapshot')).slices.project?.revision ?? 0;
      const edited = await core.invoke('edit_call', { tool: 'set_parameter', input: { name: 'base_t', value }, label: 'x', based_on });
      expect(edited.result.error).toBeNull();
      return (await core.invoke('project_snapshot')).slices.parameters.find((p) => p.name === 'base_t');
    };
    expect(await set('0.3')).toMatchObject({ expression: '0.3 mm', value: '0.30 mm' });
    expect(await set('10 / 4')).toMatchObject({ expression: '(10 / 4) * 1 mm', value: '2.50 mm' });
    expect(await set('5 mm')).toMatchObject({ expression: '5 mm', value: '5.00 mm' });
  });

  it('makes a size a parameter, renames it and deletes it, each in one step (F-102)', async () => {
    const core = createMockCore();
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    const slices = async () => (await core.invoke('project_snapshot')).slices;
    const call = async (tool: string, input: unknown) =>
      (await core.invoke('edit_call', { tool, input, label: tool, based_on: (await slices()).project!.revision })).result;
    const holes = async () => (await slices()).parts[0]!.features.find((f) => f.id === 'bolt_holes')!;
    const lifecycle = (await slices()).parts[0]!.lifecycle;

    // The four holes lie as far to one side of the middle as to the other.
    const spacing = { field: 'at[h1].at_mm[0]', value: '48 mm', axis: 'x', centred: true, places: 4 };
    expect((await holes()).sizes).toContainEqual(spacing);
    const made = await call('make_parameter', { part: 'motor_mount', id: 'bolt_holes', field: spacing.field, name: 'spacing' });
    expect(made).toMatchObject({ ok: true, measure: { value_resolved: 48, unit: 'mm', used_by: ['motor_mount/bolt_holes'] } });
    expect((await holes()).inputs.at).toMatchObject([
      { id: 'h1', at_mm: [{ expr: '-spacing / 2' }, -14] },
      { id: 'h2', at_mm: [{ expr: 'spacing / 2' }, -14] },
      { id: 'h3', at_mm: [{ expr: 'spacing / 2' }, 14] },
      { id: 'h4', at_mm: [{ expr: '-spacing / 2' }, 14] },
    ]);
    expect((await holes()).sizes.map((s) => s.field)).not.toContain(spacing.field);
    // Nothing moved, so the part's version stays.
    expect((await slices()).parts[0]!.lifecycle).toEqual(lifecycle);

    const named = async () => (await slices()).parameters.map((p) => p.name);
    expect((await call('rename_parameter', { name: 'spacing', to: 'base_t' })).error).toMatchObject({ field: 'to' });
    expect((await call('rename_parameter', { name: 'spacing', to: 'hole_gap' })).ok).toBe(true);
    expect((await holes()).inputs.at).toMatchObject([{ at_mm: [{ expr: '-hole_gap / 2' }, -14] }, {}, {}, {}]);
    expect((await slices()).parameters.find((p) => p.name === 'hole_gap')?.used_by.features).toEqual(['motor_mount/bolt_holes']);

    // plate_h uses base_t, and so does the base.
    expect((await call('delete_parameter', { name: 'base_t' })).error?.message).toBe(
      'base_t is in use by motor_mount/base, the parameter plate_h; give them a value of their own first',
    );
    expect((await call('delete_parameter', { name: 'plate_h' })).ok).toBe(true);
    expect(await named()).toEqual(['base_t', 'wall_t', 'hole_n', 'hole_gap']);
    await core.invoke('edit_undo', { based_on: (await slices()).project!.revision });
    expect(await named()).toEqual(['base_t', 'plate_h', 'wall_t', 'hole_n', 'hole_gap']);
  });

  it('suppresses, moves and changes a feature', async () => {
    const core = createMockCore();
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    const call = (input: unknown, based_on: number) =>
      core.invoke('edit_call', { tool: 'set_feature', input, label: 'edit', based_on });
    const holes = await call({ part: 'motor_mount', id: 'bolt_holes', suppressed: true }, 0);
    expect(holes.result.measure.volume_change_mm3).toBeGreaterThan(0);
    // The holes sit on the base's end face, so they stay behind the base.
    const early = await call({ part: 'motor_mount', id: 'bolt_holes', move_after: 'outline' }, 1);
    expect(early.result.error).toMatchObject({ field: 'move_after', message: 'bolt_holes uses base, which comes later' });
    await call({ part: 'motor_mount', id: 'bolt_holes', move_after: 'corners' }, 1);
    const wider = await call({ part: 'motor_mount', id: 'bolt_holes', set: { diameter_mm: 4 } }, 2);
    expect(wider.result.ok).toBe(true);
    const part = (await core.invoke('project_snapshot')).slices.parts[0];
    expect(part?.features.map((f) => f.id)).toEqual(['outline', 'base', 'corners', 'bolt_holes']);
    expect(part?.features[3]).toMatchObject({ suppressed: true, inputs: { diameter_mm: 4 } });
  });

  it('shows each part as a mesh, which an edit replaces', async () => {
    const core = createMockCore();
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    const before = (await core.invoke('project_snapshot')).slices.meshes;
    expect(before.map((m) => [m.part, m.state])).toEqual([
      ['motor_mount', 'ready'],
      ['spur_gear', 'ready'],
    ]);
    const mount = before[0]?.bodies[0];
    expect(mount).toMatchObject({ body: 'main', triangles: 12 });
    expect(mount?.faces[1]).toEqual(['base.end']);
    expect(mount?.handle).toMatch(/^[0-9a-f]{64}$/);
    const mesh = parseMesh(await core.mesh(mount?.handle ?? ''));
    expect(mesh.triangles.length / 3).toBe(12);
    // The base is 4 mm deep.
    expect(Math.max(...mesh.positions.filter((_, i) => i % 3 === 2))).toBe(4);

    await core.invoke('edit_call', {
      tool: 'set_parameter',
      input: { name: 'base_t', value: '5 mm' },
      label: 'Set base_t = 5 mm',
      based_on: 0,
    });
    const after = (await core.invoke('project_snapshot')).slices.meshes;
    expect(after[0]?.bodies[0]?.handle).not.toBe(mount?.handle);
    // The gear did not change, so its mesh is the same file.
    expect(after[1]?.bodies[0]?.handle).toBe(before[1]?.bodies[0]?.handle);
    await expect(core.mesh('0'.repeat(64))).rejects.toThrow('no mesh');

    await core.invoke('project_close');
    expect((await core.invoke('project_snapshot')).slices.meshes).toEqual([]);
  });

  it('names what a click selects, as the core does, and keeps it while the names last', async () => {
    const core = createMockCore();
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    const handle = (await core.invoke('project_snapshot')).slices.meshes[0]?.bodies[0]?.handle ?? '';
    await core.invoke('selection_set', { target: { face: { handle, face: 1 } }, add: false });
    await core.invoke('selection_set', { target: { edge: { handle, faces: [1, 2] } }, add: true });
    await core.invoke('selection_set', { target: { part: { part: 'spur_gear' } }, add: true });
    const selected = (await core.invoke('project_snapshot')).slices.selection;
    expect(selected).toEqual([
      { part: 'motor_mount', kind: 'face', reference: { face: 'base.end' } },
      { part: 'motor_mount', kind: 'edge', reference: { edge: ['base.end', 'base.side[front]'] } },
      { part: 'spur_gear', kind: 'part', reference: null },
    ]);
    // Adding what is there takes it out.
    await core.invoke('selection_set', { target: { part: { part: 'spur_gear' } }, add: true });
    expect((await core.invoke('project_snapshot')).slices.selection).toHaveLength(2);
    await expect(
      core.invoke('selection_set', { target: { face: { handle: 'gone', face: 0 } }, add: false }),
    ).rejects.toMatchObject({ code: 'not_shown' });
    await core.invoke('selection_clear');
    expect((await core.invoke('project_snapshot')).slices.selection).toEqual([]);
  });

  it('names the part a click names when two parts share a mesh, as the core does (F-109)', async () => {
    const core = createMockCore();
    await core.invoke('project_open', { folder: '/projects/car' });
    const { meshes } = (await core.invoke('project_snapshot')).slices;
    const handles = Object.fromEntries(meshes.map((m) => [m.part, m.bodies[0]?.handle ?? '']));
    // The two wheels are of one shape and stand in one place.
    expect(handles.wheel_rear).toBe(handles.wheel_front);
    expect(new Set(Object.values(handles)).size).toBe(3);
    const click = async (part?: string) => {
      await core.invoke('selection_set', { target: { face: { handle: handles.wheel_rear ?? '', face: 1, part } }, add: false });
      return (await core.invoke('project_snapshot')).slices.selection.map((s) => s.part);
    };
    expect(await click('wheel_rear')).toEqual(['wheel_rear']);
    expect(await click('wheel_front')).toEqual(['wheel_front']);
    // Without a part, the first with this mesh.
    expect(await click()).toEqual(['wheel_front']);
    // A part that does not show this mesh.
    await expect(click('nose_cone')).rejects.toMatchObject({ code: 'not_shown' });
  });

  it('offers fixes for a change that fails, one after the other, and keeps the last good state (F-214)', async () => {
    const core = createMockCore();
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    const slices = async () => (await core.invoke('project_snapshot')).slices;
    const round = { part: 'motor_mount', id: 'corners', set: { radius_mm: 30 } };
    const edit = { tool: 'set_feature', input: round, label: 'Round', based_on: 0 };
    const { result } = await core.invoke('edit_call', edit);
    expect(result.error?.code).toBe('KERNEL_FAILED');
    // The refusal shows at once; the fixes follow.
    expect((await slices()).fixes).toMatchObject({ change: 'Round', fixes: [], searching: true, previewing: null });
    await expect.poll(async () => (await slices()).fixes?.searching).toBe(false);
    const good = await slices();
    expect(good.fixes?.fixes).toEqual([
      {
        kind: 'smaller',
        sizes: [{ part: 'motor_mount', feature: 'corners', field: 'radius', was_mm: 30, value_mm: 16 }],
        change: 'corrected',
      },
      { kind: 'remove', features: [{ part: 'motor_mount', feature: 'corners' }], change: 'dropped' },
    ]);

    // A preview changes nothing, and holds the workspace.
    await core.invoke('fix_preview', { index: 0 });
    let now = await slices();
    expect(now.parts).toEqual(good.parts);
    expect(now.preview?.parts.map((p) => p.part)).toEqual(['motor_mount']);
    expect((await core.invoke('edit_call', edit)).result.error?.code).toBe('DENIED');
    await core.invoke('fix_back');
    now = await slices();
    expect([now.preview, now.fixes?.previewing, now.fixes?.fixes.length]).toEqual([null, null, 2]);

    // An accepted fix is one undo step, and ends the failure.
    await core.invoke('fix_preview', { index: 0 });
    await core.invoke('fix_accept', { label: 'Smaller' });
    now = await slices();
    expect(now.fixes).toBeNull();
    expect(now.history.undo[0]).toBe('Smaller');
    await expect(core.invoke('fix_accept', { label: 'Again' })).rejects.toMatchObject({ code: 'no_fix' });
    await core.invoke('edit_undo', { based_on: 1 });
    expect((await slices()).parts).toEqual(good.parts);
  });

  it('looks for the fixes of a part that was broken when its project opened (F-104, F-214)', async () => {
    const core = createMockCore();
    await core.invoke('project_open', { folder: '/projects/broken' });
    await expect(core.invoke('fix_search', { part: 'spur_gear' })).rejects.toMatchObject({ code: 'no_failure' });
    await core.invoke('fix_search', { part: 'motor_mount' });
    await expect
      .poll(async () => (await core.invoke('project_snapshot')).slices.fixes)
      .toMatchObject({ change: null, searching: false, fixes: [{ kind: 'smaller', change: null }, { kind: 'remove' }] });
    // A message waits for a previewed fix, and ends the others: it may change what they are for.
    core.connectModel('Mock model');
    await core.invoke('fix_preview', { index: 0 });
    await expect(core.invoke('chat_send', { text: 'Fix it' })).rejects.toMatchObject({ code: 'fix_waiting' });
    await core.invoke('fix_back');
    await core.invoke('chat_send', { text: 'Fix it' });
    expect((await core.invoke('project_snapshot')).slices.fixes).toBeNull();
  });
});
