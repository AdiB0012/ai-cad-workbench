// The edits of the project plan and what the window says about it (F-901).
import { describe, expect, it } from 'vitest';
import { CAR_PLAN, mockMerged, mockPlanProblem, mockPlanView, mockWithoutPart, NO_PLAN } from './core/mock-plan';
import type { PartView } from './core';
import type { MessageKey } from './i18n/index.svelte';
import {
  addItem,
  answerQuestion,
  dependents,
  entryName,
  heldText,
  marksOf,
  moveItem,
  newItem,
  newQuestion,
  nothingNext,
  placeItem,
  plannedName,
  planOf,
  removeItem,
  removeQuestion,
  requestFor,
  samePlan,
  setItem,
  setQuestion,
  short,
  tidy,
  whole,
  type Plan,
} from './project-plan';

const plan: Plan = whole(CAR_PLAN);
const ids = ({ items }: Plan) => items.map((item) => item.id);

/** A part as the window gets it, as far as the plan reads it. */
function part(id: string, name: string, status = 'modeled', blockers: { kind: string }[] = []): PartView {
  return { id, name, lifecycle: { status, next: { blockers } } } as unknown as PartView;
}

/** Texts as `key name=value …`, so a test reads what was said and with what. */
const t = (key: MessageKey, params: Record<string, string | number> = {}) =>
  [key, ...Object.entries(params).map(([name, value]) => `${name}=${value}`)].join(' ');

describe('the edits of a plan', () => {
  it('moves an entry up, down and behind another one, and leaves the rest in place', () => {
    const three: Plan = { items: [{ id: 'a' }, { id: 'b' }, { id: 'c' }], questions: [] };
    expect(ids(moveItem('b', -1)(three))).toEqual(['b', 'a', 'c']);
    expect(ids(moveItem('b', 1)(three))).toEqual(['a', 'c', 'b']);
    expect(ids(moveItem('c', -1)(three))).toEqual(['a', 'c', 'b']);
    expect(ids(placeItem('c', null)(three))).toEqual(['c', 'a', 'b']);
    expect(ids(placeItem('a', 'c')(three))).toEqual(['b', 'c', 'a']);
    // At an end, or beside an entry that is gone, nothing moves.
    expect(moveItem('a', -1)(three)).toBe(three);
    expect(moveItem('c', 1)(three)).toBe(three);
    expect(moveItem('x', 1)(three)).toBe(three);
    expect(placeItem('a', 'x')(three)).toBe(three);
    expect(placeItem('x', null)(three)).toBe(three);
  });

  it('takes an entry out where others name it too', () => {
    const without = removeItem('motor_mount')(plan);
    expect(ids(without)).not.toContain('motor_mount');
    expect(without.items.find((i) => i.id === 'rear_wing')?.needs).toEqual([]);
    expect(without.items.find((i) => i.id === 'body_shell')?.needs).toEqual(['servo_mount']);
    expect(without.questions.find((q) => q.id === 'motor')?.blocks).toEqual([]);
    expect(mockPlanProblem(without)).toBeNull();
  });

  it('changes one entry, and none that is gone', () => {
    const named = setItem('nose', { name: 'Nose cone' })(plan);
    expect(named.items.find((i) => i.id === 'nose')).toEqual({ id: 'nose', needs: ['chassis'], name: 'Nose cone' });
    expect(samePlan(setItem('gone', { name: 'x' })(plan), plan)).toBe(true);
    expect(addItem({ id: 'nose' })(plan)).toBe(plan);
    expect(ids(addItem({ id: 'halo' })(plan)).at(-1)).toBe('halo');
  });

  it('answers a question, opens it again, changes it and takes it out', () => {
    const answered = answerQuestion('motor', 'A 2212')(plan);
    expect(answered.questions[0]).toMatchObject({ id: 'motor', answer: 'A 2212' });
    expect(tidy(answerQuestion('motor', null)(answered)).questions[0]).toEqual(plan.questions[0]);
    const asked = newQuestion(' Which battery? ', ' A 2S pack ', plan);
    expect(asked).toEqual({ id: 'question_4', question: 'Which battery?', proposal: 'A 2S pack' });
    const more = setQuestion(asked)(plan);
    expect(more.questions).toHaveLength(4);
    expect(newQuestion('x', 'y', removeQuestion('motor')(more)).id).toBe('question_5');
    expect(setQuestion({ ...asked, proposal: 'A 3S pack' })(more).questions.at(-1)?.proposal).toBe('A 3S pack');
  });

  it('two edits in a row keep each other', () => {
    const both = [setItem('nose', { note: 'Soft tip' }), moveItem('nose', -1)].reduce((now, edit) => edit(now), plan);
    expect(ids(both).indexOf('nose')).toBe(3);
    expect(both.items[3]).toMatchObject({ note: 'Soft tip' });
  });

  it('reads the same whether an empty field is there or not', () => {
    const [a, b]: Plan[] = [
      { items: [{ id: 'a', needs: [], note: ' ', task: false, done: false }], questions: [] },
      { items: [{ id: 'a' }], questions: [] },
    ];
    expect(samePlan(a!, b!)).toBe(true);
    expect(tidy(a!)).toEqual(b);
    // What the core shows goes back as it was.
    expect(planOf(mockPlanView(CAR_PLAN, []))).toEqual(tidy(plan));
  });
});

describe('a new entry', () => {
  const parts = [part('halo', 'Halo'), part('mount_2', 'Halterung')];

  it('gets an id made from its name, and its name only where the id does not say it', () => {
    expect(newItem('Side pod', false, plan, parts)).toEqual({ item: { id: 'side_pod' } });
    expect(newItem('Vorderer Träger', false, plan, parts)).toEqual({ item: { id: 'vorderer_traeger', name: 'Vorderer Träger' } });
    expect(newItem('Drive it', true, plan, parts)).toEqual({ item: { id: 'drive_it', task: true } });
    expect(newItem('  ', false, plan, parts)).toBeNull();
    expect(plannedName('side_pod', 'Side pod')).toBeUndefined();
    expect(plannedName('side_pod', 'Left pod')).toBe('Left pod');
  });

  it('is the part of the project that has the name', () => {
    expect(newItem('halterung', false, plan, parts)).toEqual({ item: { id: 'mount_2' } });
    // A task cannot be called as a part is, and nothing is in the plan twice.
    expect(newItem('Halterung', true, plan, parts)).toEqual({ there: 'Halterung' });
    expect(newItem('chassis PLATE', false, plan, parts)).toEqual({ there: 'Chassis plate' });
  });

  it('shows a part by the name it has in the project', () => {
    const [chassis] = [plan.items[1]!];
    expect(entryName(chassis, [part('chassis', 'Floor')])).toBe('Floor');
    expect(entryName(chassis, [])).toBe('Chassis plate');
    expect(entryName({ id: 'chassis', task: true }, [part('chassis', 'Floor')])).toBe('Chassis');
  });
});

describe('what a proposal changes', () => {
  it('marks what is new, changed, moved and gone', () => {
    const after = mockMerged(plan, {
      items: [
        { id: 'battery_tray', needs: ['chassis'], after: 'motor_mount' },
        { id: 'nose', note: 'Soft tip' },
        { id: 'servo_mount', after: 'front_wing' },
      ],
      questions: [{ id: 'motor', question: 'Which motor drives the rear axle?', proposal: 'A 3650', answer: 'A 2212' }],
      remove: ['first_drive', 'tyres'],
    });
    const marks = marksOf(plan, after);
    expect([...marks.items]).toEqual([
      ['battery_tray', 'new'],
      ['nose', 'changed'],
      ['servo_mount', 'moved'],
    ]);
    expect([...marks.questions]).toEqual([['motor', 'changed']]);
    expect(marks.removedItems.map((i) => i.id)).toEqual(['first_drive']);
    expect(marks.removedQuestions.map((q) => q.id)).toEqual(['tyres']);
    expect(marksOf(plan, plan).items.size).toBe(0);
  });

  it('gives a changed question no old answer', () => {
    const asked = { id: 'scale', question: 'How wide may it be?', proposal: '280 mm' };
    expect(mockMerged(plan, { questions: [asked] }).questions[2]?.answer).toBeUndefined();
    const same = { ...asked, question: plan.questions[2]!.question };
    expect(mockMerged(plan, { questions: [same] }).questions[2]?.answer).toBe('780 mm, so that it fits the shelf');
  });
});

describe('where a plan stands', () => {
  const parts = [part('chassis', 'Chassis plate'), part('nose', 'Nose', 'checked')];

  it('names what comes next, and what the others wait for', () => {
    const shown = mockPlanView(CAR_PLAN, parts);
    expect(shown.next).toEqual(['chassis', 'servo_mount', 'front_wing', 'nose']);
    const held = (id: string) => heldText(shown.items.find((i) => i.id === id)!, shown, t);
    expect(held('motor_mount')).toBe('projectPlan.waitsForAnswer question=Which motor drives the rear axle?');
    expect(held('rear_wing')).toBe('projectPlan.waitsFor names=Motor mount');
    expect(held('nose')).toBeNull();
    expect(nothingNext(shown)).toBeNull();
  });

  it('says why there is nothing to do', () => {
    const of = (items: Plan['items'], questions: Plan['questions'] = [], at: PartView[] = []) => nothingNext(mockPlanView({ items, questions }, at));
    expect(nothingNext(NO_PLAN)).toBeNull();
    expect(of([{ id: 'a', task: true, done: true }])).toBe('projectPlan.next.done');
    expect(of([{ id: 'a' }], [{ id: 'q', question: '?', proposal: '!', blocks: ['a'] }])).toBe('projectPlan.next.questions');
    expect(of([{ id: 'a' }], [], [part('a', 'A', 'modeled', [{ kind: 'building' }])])).toBe('projectPlan.next.busy');
  });

  it('finds the entries that need one, so that no two wait for each other', () => {
    expect([...dependents(plan, 'motor_mount')].sort()).toEqual(['body_shell', 'first_drive', 'rear_wing']);
    expect([...dependents(plan, 'first_drive')]).toEqual([]);
    const round = setItem('chassis', { needs: ['rear_wing'] })(plan);
    expect(mockPlanProblem(round)).toContain('in a circle');
  });

  it('keeps the entry of a part that is gone, under the name the part had', () => {
    const without = mockWithoutPart(plan, part('nose', 'Nose cone'));
    expect(without.items.find((i) => i.id === 'nose')).toMatchObject({ name: 'Nose cone' });
    expect(mockPlanView(without, []).items.find((i) => i.id === 'nose')?.status).toBe('planned');
  });

  it('asks the assistant for one entry with its note and what was answered about it', () => {
    const answered = answerQuestion('motor', 'A 2212 outrunner')(plan);
    const shown = mockPlanView(answered, parts);
    const mount = shown.items.find((i) => i.id === 'motor_mount')!;
    expect(requestFor(mount, shown, t).split('\n')).toEqual([
      'projectPlan.request name=Motor mount id=motor_mount',
      'Holds the motor behind the driver, with M3 screws',
      'Which motor drives the rear axle? A 2212 outrunner',
    ]);
    expect(short('abcdef', 4)).toBe('abc…');
  });
});
