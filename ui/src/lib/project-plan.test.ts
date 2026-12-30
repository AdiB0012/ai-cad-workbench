// The edits of the project plan and what the window says about it (F-901).
import { describe, expect, it } from 'vitest';
import { CAR_PLAN, mockMerged, mockPlanProblem, mockPlanView, mockWithoutPart, NO_PLAN } from './core/mock-plan';
import type { PartView } from './core';
import type { MessageKey } from './i18n/index.svelte';
import {
  addItem,
  addQuestion,
  answerQuestion,
  answerTyped,
  askAnew,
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
  proposeAnswer,
  removeItem,
  removeQuestion,
  requestFor,
  requestForAll,
  samePlan,
  setBlock,
  setItem,
  setNeed,
  short,
  ticksWith,
  tidy,
  toBeBuilt,
  whole,
  type Plan,
} from './project-plan';

const plan: Plan = whole(CAR_PLAN);
const ids = ({ items }: Plan) => items.map((item) => item.id);

/** A part as the window gets it, as far as the plan reads it. */
function part(id: string, name: string, status = 'modeled', blockers: { kind: string }[] = []): PartView {
  return { id, name, features: [], lifecycle: { status, next: { blockers } } } as unknown as PartView;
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
    const more = addQuestion(asked)(plan);
    expect(more.questions).toHaveLength(4);
    expect(newQuestion('x', 'y', removeQuestion('motor')(more)).id).toBe('question_5');
    expect(proposeAnswer(asked.id, 'A 3S pack')(more).questions.at(-1)?.proposal).toBe('A 3S pack');
    // An answer belongs to the question it was given to.
    expect(askAnew('motor', answered.questions[0]!.question)(answered).questions[0]?.answer).toBe('A 2212');
    expect(askAnew('motor', 'Which motor, and where?')(answered).questions[0]?.answer).toBeUndefined();
  });

  it('takes what stands in the fields as answers to the questions that are open', () => {
    const typed = { motor: ' A 2212 ', tyres: '  ', gone: 'x', [plan.questions[2]!.id]: 'Another answer' };
    const after = answerTyped(typed)(plan);
    expect(after.questions[0]?.answer).toBe('A 2212');
    expect(after.questions[1]?.answer).toBeUndefined();
    expect(after.questions[2]?.answer).toBe(plan.questions[2]!.answer);
    expect(samePlan(answerTyped({})(plan), plan)).toBe(true);
  });

  it('two edits in a row keep each other', () => {
    const both = [setItem('nose', { note: 'Soft tip' }), moveItem('nose', -1)].reduce((now, edit) => edit(now), plan);
    expect(ids(both).indexOf('nose')).toBe(3);
    expect(both.items[3]).toMatchObject({ note: 'Soft tip' });
    // Each changes one field or adds one id, so it does not matter what the window showed when it was made.
    const edits = [
      askAnew('motor', 'Which motor, and where?'),
      proposeAnswer('motor', 'A 3650'),
      setBlock('motor', 'chassis', true),
      setBlock('motor', 'nose', true),
      setBlock('motor', 'chassis', false),
      setNeed('nose', 'chassis', true),
      setNeed('nose', 'servo_mount', true),
    ];
    const all = edits.reduce((now, edit) => edit(now), plan);
    expect(all.questions[0]).toEqual({
      ...plan.questions[0],
      question: 'Which motor, and where?',
      proposal: 'A 3650',
      blocks: [...(plan.questions[0]!.blocks ?? []), 'nose'],
    });
    const needed = plan.items.find((i) => i.id === 'nose')!.needs ?? [];
    expect(all.items.find((i) => i.id === 'nose')?.needs).toEqual([...needed.filter((id) => id !== 'chassis' && id !== 'servo_mount'), 'chassis', 'servo_mount']);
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
      remove: ['first_drive'],
      remove_questions: ['tyres'],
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

  it('puts entries behind the ones they name, as the core does', () => {
    const small: Plan = whole({ items: [{ id: 'coupon', task: true }, { id: 'floor' }, { id: 'wing' }], questions: [] });
    const order = (items: { id: string; after?: string }[]) => ids(mockMerged(small, { items }));
    // Behind one that the call adds further down, and several behind one in the order of the call.
    const items = [{ id: 'nose', after: 'deck' }, { id: 'deck', after: 'floor' }, { id: 'halo' }, { id: 'tail', after: 'deck' }];
    expect(order(items)).toEqual(['coupon', 'floor', 'deck', 'nose', 'tail', 'wing', 'halo']);
    // Behind itself, behind one that is gone and behind each other they stay.
    expect(order([{ id: 'floor', after: 'floor' }])).toEqual(['coupon', 'floor', 'wing']);
    expect(order([{ id: 'coupon', after: 'gone' }])).toEqual(['coupon', 'floor', 'wing']);
    expect(order([{ id: 'wing', after: 'floor' }, { id: 'floor', after: 'wing' }, { id: 'coupon', after: 'wing' }])).toEqual(['floor', 'wing', 'coupon']);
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

  it('asks the assistant for one entry by its name and id, without quoting the plan', () => {
    const mount = mockPlanView(plan, parts).items.find((i) => i.id === 'motor_mount')!;
    expect(mount.note).not.toBe('');
    expect(requestFor(mount, t)).toBe('projectPlan.request name=Motor mount id=motor_mount');
  });

  it('asks for several parts in one request, each by its name and id', () => {
    const items = mockPlanView(plan, parts).items.filter((i) => i.id === 'motor_mount' || i.id === 'nose');
    const [mount, nose] = ['projectPlan.requestPart name=Motor mount id=motor_mount', 'projectPlan.requestPart name=Nose id=nose'];
    expect(requestForAll(items, t)).toBe(`projectPlan.requestAll parts=${mount}, ${nose}`);
  });

  it('ticks what a part needs first with it, and unticks what needs it', () => {
    const items = mockPlanView(plan, []).items;
    const ticks = (from: string[], id: string, on: boolean, of = items) => [...ticksWith(of, [], new Set(from), id, on)].sort();
    // The body stands on both mounts, and those on the chassis. The coupon is a task, so nobody builds it.
    expect(ticks([], 'body_shell', true)).toEqual(['body_shell', 'chassis', 'motor_mount', 'servo_mount']);
    expect(ticks(['nose'], 'servo_mount', true)).toEqual(['chassis', 'nose', 'servo_mount']);
    expect(ticks(['body_shell', 'chassis', 'motor_mount', 'servo_mount'], 'servo_mount', false)).toEqual(['chassis', 'motor_mount']);
    expect(ticks(['chassis', 'front_wing', 'nose'], 'chassis', false)).toEqual([]);
    // What has a shape already needs no tick, and neither does what only that one needed.
    const modeled = (id: string) => items.map((item) => (item.id === id ? { ...item, status: 'modeled' as const } : item));
    expect(ticks([], 'nose', true, modeled('chassis'))).toEqual(['nose']);
    expect(ticks([], 'front_wing', true, modeled('nose'))).toEqual(['front_wing']);
    // A task between two parts ties them until it is done, and is not ticked itself.
    const between = (done: boolean) =>
      items.map((item) => (item.id === 'fit_coupon' ? { ...item, needs: ['nose'], done } : item.id === 'rear_wing' ? { ...item, needs: ['fit_coupon'] } : item));
    expect(ticks([], 'rear_wing', true, between(false))).toEqual(['chassis', 'nose', 'rear_wing']);
    expect(ticks(['chassis', 'nose', 'rear_wing'], 'nose', false, between(false))).toEqual(['chassis']);
    expect(ticks([], 'rear_wing', true, between(true))).toEqual(['rear_wing']);
  });

  it('offers to build a part until it has a shape', () => {
    const at = (view: PartView[], id = 'nose') => toBeBuilt(mockPlanView(plan, view).items.find((i) => i.id === id)!, view);
    expect(at([])).toBe(true);
    expect(at([part('nose', 'Nose', 'planned')])).toBe(true);
    expect(at([part('nose', 'Nose', 'modeled')])).toBe(false);
    // One that does not rebuild is to be mended, not built.
    const broken = part('nose', 'Nose', 'planned');
    expect(at([{ ...broken, lifecycle: { ...broken.lifecycle, failed: true } }])).toBe(false);
    expect(at([], 'fit_coupon')).toBe(false);
  });

  it('shortens a long text', () => {
    expect(short('abcdef', 4)).toBe('abc…');
  });
});
