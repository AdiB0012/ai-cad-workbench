// The mocked core's project plan (F-901): what `acw-core/src/project_plan.rs`
// and `acw-tools/src/project_plan.rs` do, as far as the window can tell.
import { readable } from '../names.svelte';
import { whole, type Plan } from '../project-plan';
import { isMade } from '../references';
import type { PartView, PlannedItem, PlannedQuestion, ProjectPlan, ProjectPlanView } from './types';

/** What `propose_project_plan` takes: what it adds or changes, and what it drops. */
interface Proposed {
  items?: (Partial<PlannedItem> & { id: string; after?: string })[];
  questions?: PlannedQuestion[];
  remove?: string[];
  remove_questions?: string[];
}

/** The plan with what `input` proposes: what it leaves out stays as it is. */
export function mockMerged(plan: Plan, input: unknown): Plan {
  const { items = [], questions = [], remove = [], remove_questions = [] } = (input ?? {}) as Proposed;
  const left = (ids: string[] | undefined) => ids?.filter((id) => !remove.includes(id));
  const list: PlannedItem[] = plan.items.filter((item) => !remove.includes(item.id)).map((item) => ({ ...item, needs: left(item.needs) }));
  for (const { after: _, ...proposed } of items) {
    const at = list.findIndex((item) => item.id === proposed.id);
    if (at < 0) list.push(proposed);
    else list[at] = { ...list[at], ...proposed };
  }
  // Behind one entry, several stand in the order of the call. One that would go behind itself in the end stays.
  const behind = new Map(items.flatMap(({ id, after }) => (after !== undefined && list.some((item) => item.id === after) ? [[id, after] as const] : [])));
  const circles = (id: string): boolean => {
    let at = behind.get(id);
    for (let i = 0; i < behind.size && at !== undefined && at !== id; i += 1) at = behind.get(at);
    return at === id;
  };
  const moves = [...behind].filter(([id]) => !circles(id));
  const follow = (item: PlannedItem): PlannedItem[] => [item, ...moves.filter(([, after]) => after === item.id).flatMap(([id]) => follow(list.find((one) => one.id === id)!))];
  const placed = list.filter((item) => !moves.some(([id]) => id === item.id)).flatMap(follow);
  const asked: PlannedQuestion[] = plan.questions.filter((q) => !remove_questions.includes(q.id)).map((q) => ({ ...q, blocks: left(q.blocks) }));
  for (const question of questions) {
    const at = asked.findIndex((q) => q.id === question.id);
    if (at < 0) asked.push(question);
    else asked[at] = { ...asked[at]!, answer: asked[at]!.question === question.question ? asked[at]!.answer : undefined, ...question };
  }
  return { items: placed, questions: asked };
}

/** Entries that need each other, the first one again at the end. */
function circle({ items }: Plan): string[] | null {
  const needs = (id: string) => items.find((item) => item.id === id)?.needs ?? [];
  const walk = (way: string[]): string[] | null => {
    for (const next of needs(way.at(-1)!)) {
      if (way.includes(next)) return [...way.slice(way.indexOf(next)), next];
      const found = walk([...way, next]);
      if (found) return found;
    }
    return null;
  };
  for (const { id } of items) {
    const found = walk([id]);
    if (found) return found;
  }
  return null;
}

/** Why the core does not keep `plan`, in its words, or `null`. */
export function mockPlanProblem(plan: Plan): string | null {
  const ids = plan.items.map((item) => item.id);
  const twice = ids.find((id, i) => ids.indexOf(id) !== i);
  if (twice) return `two entries have the id "${twice}"`;
  const unknown = plan.items.find((item) => item.needs?.some((id) => !ids.includes(id)));
  if (unknown) return `what "${unknown.id}" needs names an entry which is not in the plan`;
  const round = circle(plan);
  return round && `its entries need each other in a circle: ${round.join(' needs ')}`;
}

/** The plan with the answers a kept stage of a run was built with (F-215). */
export function mockAnswered(plan: Plan, answers: readonly { id: string; answer: string }[]): Plan {
  return { ...plan, questions: plan.questions.map((q) => ({ ...q, answer: answers.find(({ id }) => id === q.id)?.answer ?? q.answer })) };
}

/** The entry of the part that is gone keeps the name the part had. */
export function mockWithoutPart(plan: Plan, part: PartView): Plan {
  const name = part.name === readable(part.id) ? undefined : part.name;
  return { ...plan, items: plan.items.map((item) => (item.id === part.id && !item.task ? { ...item, name } : item)) };
}

/** The plan slice: where each entry stands, from the parts as the window shows them. */
export function mockPlanView(planned: ProjectPlan, parts: PartView[]): ProjectPlanView {
  const plan = whole(planned);
  const at = (item: PlannedItem) => (item.task ? undefined : parts.find((part) => part.id === item.id));
  const finished = (item: PlannedItem) => (item.task ? item.done === true : at(item)?.not_printed ? status(item) !== 'planned' : at(item)?.lifecycle.status === 'fit_confirmed');
  const status = (item: PlannedItem) => (item.task ? null : (at(item)?.lifecycle.status ?? 'planned'));
  const there = new Set(plan.items.filter((item) => finished(item) || !['planned', null].includes(status(item))).map((item) => item.id));
  const items = plan.items.map((item) => {
    const part = at(item);
    return {
      id: item.id,
      name: part?.name ?? item.name ?? readable(item.id),
      planned_name: item.name ?? null,
      task: item.task ?? false,
      needs: item.needs ?? [],
      note: item.note ?? null,
      done: item.done ?? false,
      status: status(item),
      exists: part !== undefined,
      finished: finished(item),
      waits_for: there.has(item.id) ? [] : (item.needs ?? []).filter((id) => !there.has(id)),
      asks: there.has(item.id) ? [] : plan.questions.filter((q) => !q.answer && q.blocks?.includes(item.id)).map((q) => q.id),
    };
  });
  const busy = (id: string) => {
    const blockers = parts.find((part) => part.id === id)?.lifecycle.next.blockers ?? [];
    return blockers.length > 0 && blockers.every((b) => b.kind === 'building' || b.kind === 'unchecked');
  };
  const ready = items.filter((item) => !item.finished && item.waits_for.length + item.asks.length === 0 && (item.task || !busy(item.id)));
  const later = (item: (typeof items)[number]) => item.status !== null && !['planned', 'modeled'].includes(item.status);
  // One print the user can report on comes first, as in the core.
  const asks = (id: string) => parts.find((part) => part.id === id)?.prints.some((print) => print.asks && print.test_piece === null && !print.outdated) === true;
  const report = ready.find((item) => item.status === 'printed' && asks(item.id));
  const rest = ready.filter((item) => item !== report);
  return {
    items,
    questions: plan.questions.map((q) => ({ ...q, blocks: q.blocks ?? [], answer: q.answer ?? null })),
    next: [...(report ? [report] : []), ...rest.filter((item) => !later(item)), ...rest.filter(later)].map((item) => item.id),
    unplanned: plan.items.length + plan.questions.length === 0 ? [] : parts.filter((part) => isMade(part) && !plan.items.some((item) => !item.task && item.id === part.id)).map((part) => part.id),
  };
}

/** A project without a plan. */
export const NO_PLAN: ProjectPlanView = { items: [], questions: [], next: [], unplanned: [] };

/** The plan of a car whose first parts are there (F-901): one question holds up its motor mount. */
export const F1_PLAN: ProjectPlan = {
  items: [
    { id: 'fit_coupon', name: 'Print the fit coupon', task: true, done: true },
    { id: 'chassis_tub', note: 'In two pieces: it is longer than the plate of the printer' },
    { id: 'front_axle_carrier', needs: ['chassis_tub'] },
    { id: 'rear_axle_carrier', needs: ['chassis_tub'] },
    { id: 'motor_mount', needs: ['chassis_tub', 'fit_coupon'], note: 'Holds the motor behind the driver, with M3 screws' },
    { id: 'gear_cover', needs: ['motor_mount'] },
    { id: 'battery_strap', needs: ['chassis_tub'] },
    { id: 'servo_tray', needs: ['chassis_tub'] },
    { id: 'steering_rack_mount', needs: ['servo_tray'] },
    { id: 'receiver_box', needs: ['chassis_tub'] },
    { id: 'body_loft', name: 'Agree on the body loft', task: true },
    { id: 'nose_cone', needs: ['chassis_tub'] },
    { id: 'front_wing', needs: ['chassis_tub'] },
    { id: 'engine_cover', needs: ['chassis_tub'] },
    { id: 'rear_wing', needs: ['body_loft'] },
    { id: 'diffuser', needs: ['body_loft'] },
    { id: 'sidepod_left', name: 'Left sidepod', needs: ['body_loft'] },
    { id: 'sidepod_right', name: 'Right sidepod', needs: ['sidepod_left'], note: 'Mirror of the left one' },
    { id: 'first_drive', name: 'First drive', task: true, needs: ['sidepod_right', 'rear_wing'] },
  ],
  questions: [
    { id: 'nose', question: 'Split the nose in 3 or 4 pieces?', proposal: '3 pieces: the longest one is 248 mm, and the plate takes 256 mm', blocks: ['nose_cone'] },
    { id: 'servo', question: 'Which steering servo?', proposal: 'The Hitec HS-422 from the library', answer: 'The Hitec HS-422' },
    { id: 'battery', question: 'Battery: 2S 4000 or 5000 mAh?', proposal: '5000 mAh: it sets the width of the chassis and the weight split', blocks: ['sidepod_left', 'sidepod_right'] },
    { id: 'tyres', question: 'Are the tyres bought or printed?', proposal: 'Bought rubber tyres on printed rims' },
  ],
};

export const CAR_PLAN: ProjectPlan = {
  items: [
    { id: 'fit_coupon', name: 'Print the fit coupon', task: true, done: true },
    { id: 'chassis', name: 'Chassis plate', note: 'Two pieces: it is longer than the plate of the printer' },
    { id: 'motor_mount', needs: ['fit_coupon', 'chassis'], note: 'Holds the motor behind the driver, with M3 screws' },
    { id: 'servo_mount', name: 'Steering servo mount', needs: ['chassis'], note: 'Between the front wheels' },
    { id: 'nose', needs: ['chassis'] },
    { id: 'front_wing', needs: ['nose'] },
    { id: 'rear_wing', needs: ['motor_mount'], note: 'Screwed onto the gearbox' },
    { id: 'body_shell', needs: ['motor_mount', 'servo_mount'], note: 'Comes off with four screws' },
    { id: 'first_drive', name: 'First drive', task: true, needs: ['body_shell', 'front_wing', 'rear_wing'] },
  ],
  questions: [
    { id: 'motor', question: 'Which motor drives the rear axle?', proposal: 'A 3650 brushless motor, the usual size for 1:10 cars', blocks: ['motor_mount'] },
    { id: 'tyres', question: 'Are the tyres bought or printed?', proposal: 'Bought rubber tyres on printed rims', blocks: ['body_shell'] },
    { id: 'scale', question: 'How long may the car be?', proposal: '800 mm, which is 1:7', answer: '780 mm, so that it fits the shelf' },
  ],
};
