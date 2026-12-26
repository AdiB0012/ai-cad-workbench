// What the project remembers, as the window changes it (F-212, NF-12).
import { describe, expect, it } from 'vitest';
import { createMockCore } from './core/mock';
import { DECIDED } from './core/mock-decisions';
import { CoreState } from './core-state.svelte';
import {
  addDecision,
  changeDecision,
  DECISION_CHARS,
  DECISIONS_MAX,
  decisionOf,
  decisionProblem,
  decisionsLocked,
  decisionsOf,
  removeDecision,
  sameDecision,
} from './decisions';
import EN from './i18n/en.json';
import DE from './i18n/de.json';

const [M3, WALLS, PETG] = DECIDED.map((it) => it.decision) as [string, string, string];

async function start(folder = '/projects/decided') {
  const mock = createMockCore();
  const state = new CoreState(mock);
  await state.start();
  await state.run('project_open', { folder });
  return { mock, state };
}

const words = (state: CoreState) => state.decisions.map((it) => it.decision);

describe('a decision', () => {
  it('is one line, and capitals, spaces and a full stop tell none apart', () => {
    expect(decisionOf('  Always\n M3  ', '  ')).toEqual({ decision: 'Always M3' });
    expect(decisionOf('Always M3', ' one  key ')).toEqual({ decision: 'Always M3', why: 'one key' });
    expect(sameDecision('always  m3.', 'Always M3')).toBe(true);
    expect(sameDecision('Always M4', 'Always M3')).toBe(false);
  });

  it('is told apart from the others on the list, but not from the one it changes', async () => {
    const { state } = await start();
    expect(decisionProblem('always m3 screws in heat inserts.', state.decisions, null)).toBe('decisions.twice');
    expect(decisionProblem('Always M3 screws in HEAT inserts', state.decisions, M3)).toBeNull();
    const many = Array.from({ length: DECISIONS_MAX }, (_, n) => ({ decision: `Rule ${n}`, why: null, made: '', own: true }));
    expect(decisionProblem('One more', many, null)).toBe('decisions.full');
    expect(decisionProblem('Another', many, 'Rule 3')).toBeNull();
    for (const texts of [EN, DE]) expect(texts['decisions.full']).toContain(`${DECISIONS_MAX}`);
    expect(DECISION_CHARS).toBe(200);
  });
});

describe('the list', () => {
  it('takes two quick changes, each on what the one before left', async () => {
    const { state } = await start();
    await Promise.all([
      state.editDecisions(addDecision({ decision: 'Black parts only' }), 'Add'),
      state.editDecisions(changeDecision(M3, { decision: 'Always M4' }), 'Change'),
      state.editDecisions(removeDecision(WALLS), 'Remove'),
    ]);
    expect(words(state)).toEqual(['Always M4', PETG, 'Black parts only']);
    // What was not touched keeps its date and its reason; what was gets a new date.
    expect(state.decisions[1]).toMatchObject({ why: 'It stays in the sun', made: DECIDED[2]!.made });
    expect(state.decisions[0]!.made).not.toBe(DECIDED[0]!.made);
    expect(state.history.undo.slice(0, 3)).toEqual(['Remove', 'Change', 'Add']);
    await state.run('edit_undo', { based_on: state.project!.revision });
    expect(words(state)).toEqual(['Always M4', WALLS, PETG, 'Black parts only']);
  });

  it('sends nothing for a change that changes nothing', async () => {
    const { mock, state } = await start();
    const sent = () => mock.calls.filter((call) => call.command === 'edit_call').length;
    const before = sent();
    expect(await state.editDecisions(changeDecision(M3, decisionsOf(state.decisions)[0]!), 'Same')).toBeNull();
    // Nor does a change of one that is gone make it anew.
    expect(await state.editDecisions(changeDecision('Gone', { decision: 'Always M5' }), 'Gone')).toBeNull();
    expect(sent()).toBe(before);
  });

  it('keeps apart what came with the project until the user confirms it', async () => {
    const { state } = await start();
    const own = () => state.decisions.map((it) => it.own);
    expect(own()).toEqual([true, true, false]);
    // An edit beside it does not make it the user's.
    await state.editDecisions(addDecision({ decision: 'Black parts only' }), 'Add');
    expect(own()).toEqual([true, true, false, true]);
    const revision = state.project!.revision;
    expect(await state.confirmDecision(PETG)).toBe(true);
    expect(own()).toEqual([true, true, true, true]);
    expect(state.project!.revision).toBe(revision);
    expect(await state.confirmDecision('Gone')).toBe(false);
  });

  it('finds a decision whatever its spaces', () => {
    const views = [{ decision: ' Walls  of 2 mm', why: null, made: '', own: false }];
    const list = decisionsOf(views);
    expect(removeDecision(views[0]!.decision)(list)).toEqual([]);
    const thicker = { decision: 'Walls of 3 mm' };
    expect(changeDecision(views[0]!.decision, thicker)(list)).toEqual([thicker]);
  });

  it('is locked while the assistant works or its tool waits for the user', async () => {
    const { state } = await start();
    expect(decisionsLocked(state)).toBeNull();
    state.chat = { ...state.chat, waiting: 'confirmation' };
    expect(decisionsLocked(state)).toBe('decisions.toolWaits');
    state.chat = { ...state.chat, waiting: null, turn: 7 };
    expect(decisionsLocked(state)).toBe('design.busy');
  });
});
