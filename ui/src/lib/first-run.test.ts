import { afterEach, describe, expect, it } from 'vitest';
import { createMockCore, defaultModels, MOCK_MODEL } from './core/mock';
import type { Blocker, LifecycleStatus, PartView, Slices } from './core';
import {
  calibrated,
  couponPair,
  firstOpenStep,
  firstPart,
  firstWay,
  GUIDE_STEPS,
  minutesTaken,
  modelGap,
  mountRequest,
  mountStage,
  stepDone,
  type GuideFacts,
} from './first-run';
import { setLocale } from './i18n/index.svelte';

afterEach(() => setLocale('en'));

/** The mocked core's slices after a project opened, as the guide reads them. */
async function slicesOf(folder?: string, connected: string | null = MOCK_MODEL): Promise<Slices> {
  const core = createMockCore(undefined, undefined, undefined, connected);
  if (folder) await core.invoke('project_open', { folder });
  return (await core.invoke('project_snapshot')).slices;
}

function factsOf(slices: Slices): GuideFacts {
  return { ...slices, firstRun: slices.first_run };
}

/** `part` at `status`, with what blocks its next step. */
function at(part: PartView, status: LifecycleStatus, blockers: Blocker[] = []): PartView {
  return { ...part, lifecycle: { ...part.lifecycle, status, next: { ...part.lifecycle.next, blockers } } };
}

describe('the first-run guide (NF-18)', () => {
  it('starts at the printer and goes on to the first step that is not done', async () => {
    const slices = await slicesOf(undefined, null);
    const facts = factsOf(slices);
    expect(GUIDE_STEPS.map((step) => stepDone(step, facts))).toEqual([false, false, false, false]);
    expect(firstOpenStep(facts)).toBe('printer');
    facts.firstRun = { ...facts.firstRun, printer_picked: true };
    expect(firstOpenStep(facts)).toBe('model');
    facts.chat = { ...facts.chat, model: 'claude-sonnet-5-5' };
    expect(firstOpenStep(facts)).toBe('part');
    facts.firstRun = { ...facts.firstRun, printable_s: 540 };
    expect(firstOpenStep(facts)).toBe('coupon');
  });

  it('says what the model in use still needs', async () => {
    const facts = factsOf(await slicesOf(undefined, null));
    expect(modelGap(facts)).toBe('none');
    const using = (change: Partial<GuideFacts>): GuideFacts => ({
      ...facts,
      chat: { ...facts.chat, model: 'claude-sonnet-5-5' },
      ...change,
    });
    const claude = { ...defaultModels(), provider: 'anthropic' as const };
    expect(modelGap(using({ models: claude }))).toBe('no_key');
    const keys = { providers: [{ provider: 'anthropic', saved: true }], error: null };
    // Until detection answers, nobody knows whether the key or the model works.
    expect(modelGap(using({ models: claude, keys }))).toBe('checking');
    const answered = { ...claude, anthropic: { ...claude.anthropic, capabilities: { ...claude.anthropic.capabilities!, detected: true } } };
    expect(modelGap(using({ models: answered, keys }))).toBeNull();
    expect(modelGap(using({ models: claude, keys, privacy: { ...facts.privacy, local_only: true } }))).toBe('local_only');
    const capabilities = { ...claude.anthropic.capabilities!, error: { code: 'model_refused', detail: '401' } };
    const refused = { ...claude, anthropic: { ...claude.anthropic, capabilities } };
    expect(modelGap(using({ models: refused, keys }))).toBe('refused');
    const plan = { ...defaultModels(), provider: 'claude_code' as const };
    expect(modelGap(using({ models: { ...plan, claude_code: { ...plan.claude_code, signed_in: false } } }))).toBe('signed_out');
    const known = { ...plan.claude_code.capabilities!, detected: true };
    expect(modelGap(using({ models: { ...plan, claude_code: { ...plan.claude_code, signed_in: true, capabilities: known } } }))).toBeNull();
    const talks = { ...facts.chat, model: 'tiny', abilities: { ...facts.chat.abilities, tools: false } };
    expect(modelGap({ ...facts, chat: talks })).toBe('no_tools');
  });

  it('waits for detection before it goes on, but not when it opens', async () => {
    const facts = factsOf(await slicesOf('/projects/gearbox', null));
    facts.firstRun = { ...facts.firstRun, printer_picked: true };
    facts.chat = { ...facts.chat, model: 'claude-sonnet-5-5' };
    facts.keys = { providers: [{ provider: 'anthropic', saved: true }], error: null };
    facts.models = { ...defaultModels(), provider: 'anthropic' };
    facts.parts = [];
    expect(modelGap(facts)).toBe('checking');
    expect(stepDone('model', facts)).toBe(false);
    expect(firstOpenStep(facts)).toBe('part');
    expect(mountStage(facts)).toBe('ask');
  });

  it('offers the way that needs least first', async () => {
    const facts = factsOf(await slicesOf(undefined, null));
    expect(firstWay(facts)).toBe('claude_code');
    const without = { ...facts.models, claude_code: { ...facts.models.claude_code, found: false } };
    expect(firstWay({ ...facts, models: without })).toBe('anthropic');
    expect(firstWay({ ...facts, privacy: { ...facts.privacy, local_only: true } })).toBe('openai_compatible');
    expect(firstWay({ ...facts, models: { ...without, provider: 'openai_compatible' } })).toBe('openai_compatible');
  });

  it('follows the first part from the project to the slicer', async () => {
    expect(mountStage(factsOf(await slicesOf()))).toBe('project');
    const facts = factsOf(await slicesOf('/projects/gearbox'));
    const [mount] = facts.parts as [PartView];
    const none = { ...facts, parts: [] };
    expect(mountStage(none)).toBe('ask');
    expect(mountStage({ ...none, chat: { ...none.chat, model: null } })).toBe('model');
    expect(mountStage({ ...none, chat: { ...none.chat, turn: 2 } })).toBe('wait');
    const waiting = (['answers', 'approval', 'confirmation', 'review'] as const).map((w) =>
      mountStage({ ...none, chat: { ...none.chat, waiting: w } }),
    );
    expect(waiting).toEqual(['answer', 'plan', 'allow', 'accept']);

    const stage = (status: LifecycleStatus, blockers: Blocker[] = []) =>
      mountStage({ ...facts, parts: [at(mount, status, blockers)] });
    expect(stage('modeled', [{ kind: 'building' }])).toBe('checking');
    expect(stage('modeled', [{ kind: 'unchecked', check: 'min_wall' }])).toBe('checking');
    // A check that failed is not run again until the part changes.
    const parts = [at(mount, 'modeled', [{ kind: 'unchecked', check: 'min_wall' }])];
    const [checks] = facts.checks.filter((c) => c.part === mount.id);
    const error = { code: 'worker_failed', detail: 'the worker stopped' };
    expect(mountStage({ ...facts, parts, checks: [{ ...checks!, state: 'checked', error }] })).toBe('unchecked');
    // The other checks still wait for the worker.
    expect(mountStage({ ...facts, parts, checks: [{ ...checks!, state: 'checking', error }] })).toBe('checking');
    expect(stage('modeled', [{ kind: 'finding', check: 'overhang', outcome: 'warn' }])).toBe('fix');
    expect(stage('planned', [{ kind: 'does_not_rebuild' }])).toBe('fix');
    expect(stage('checked')).toBe('save');
    expect(stage('print_ready')).toBe('done');
    expect(stage('printed', [{ kind: 'fit_unconfirmed', print: 1 }])).toBe('done');
    // An empty part, as after "New part", is not the first part yet.
    expect(mountStage({ ...facts, parts: [{ ...at(mount, 'planned'), features: [] }] })).toBe('ask');
  });

  it('takes the part that can be printed, else the newest', async () => {
    const facts = factsOf(await slicesOf('/projects/gearbox'));
    const begun = (part: PartView, at: string): PartView => ({
      ...part,
      features: part.features.map((f) => ({ ...f, intent: { text: 'why', author: 'ai', at } })),
    });
    // The core lists parts by name, not by age: here the first one is newer.
    const mount = begun(facts.parts[0]!, '2026-12-23T08:00:00Z');
    const gear = begun(facts.parts[1]!, '2026-12-01T08:00:00Z');
    expect(firstPart({ ...facts, parts: [at(mount, 'checked'), at(gear, 'checked')] })?.id).toBe(mount.id);
    expect(firstPart({ ...facts, parts: [at(gear, 'checked'), at(mount, 'checked')] })?.id).toBe(mount.id);
    expect(firstPart({ ...facts, parts: [at(mount, 'checked'), at(gear, 'print_ready')] })?.id).toBe(gear.id);
  });

  it('prints the coupon for the printer and material of the first part', async () => {
    const facts = factsOf(await slicesOf('/projects/gearbox'));
    const target = firstPart(facts)?.made_for?.target;
    const pair = couponPair(facts);
    expect(pair).toEqual({ printer: target?.printer.id, material: target?.material.id });
    expect(calibrated(facts)).toBe(false);
    const tables = facts.fits.tables.map((x) =>
      x.printer === pair.printer && x.material === pair.material ? { ...x, calibrated: true } : x,
    );
    expect(calibrated({ ...facts, fits: { ...facts.fits, tables } })).toBe(true);
    // Without a project, the pair new projects start with.
    const closed = factsOf(await slicesOf());
    expect(couponPair(closed)).toEqual({ printer: closed.printers.default, material: closed.fits.materials[0]?.id });
  });

  it('writes a complete request in the user language', () => {
    const request = mountRequest();
    expect(request).toContain('50 x 40 mm and 4 mm thick');
    expect(request).toContain('two 9.5 mm in front of and behind it');
    expect(request).not.toContain('{');
    setLocale('de');
    expect(mountRequest()).toContain('zwei 9,5 mm vor und hinter der Mitte');
    expect(mountRequest()).not.toContain('{');
  });

  it('rounds the time up to whole minutes', () => {
    expect([1, 60, 61, 899, 900, 901].map(minutesTaken)).toEqual([1, 1, 2, 15, 15, 16]);
  });
});
