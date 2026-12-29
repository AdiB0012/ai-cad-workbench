// The places on a plan card while the user edits them (F-204, F-404, F-407):
// where each component stands and how it is turned, and how large each room
// for them is, as the texts of the card's fields. The core tries an edit
// with every component at its real size and says what does not go together.
import { quantity, shown } from './assembly';
import { clashDetail, clashLabel, clashStatus, roomDetail, roomLabel, roomStatus } from './collisions';
import type { InputValue, PlanInput, PlanTried } from './core';
import { inlined } from './plan-size';

/** Where a component of the plan stands, as typed: `space` is empty for none, and `length` for one that has its own. */
export interface PlacedDraft {
  space: string;
  at: string[];
  turn: string[];
  length: string;
}

/** The corners of a room of the plan, as typed. */
export interface RoomDraft {
  from: string[];
  to: string[];
}

export interface LayoutDraft {
  components: PlacedDraft[];
  spaces: RoomDraft[];
}

const three = (values: InputValue[] | undefined): string[] => [0, 1, 2].map((i) => shown(values?.[i] ?? 0));

/** The fields for what `plan` puts in place, in its order. */
export function layoutDraft({ components = [], spaces = [] }: PlanInput): LayoutDraft {
  return {
    components: components.map(({ space = '', at_mm, turn_deg, length_mm }) => ({
      space,
      at: three(at_mm),
      turn: three(turn_deg),
      length: length_mm === undefined ? '' : shown(length_mm),
    })),
    spaces: spaces.map(({ from_mm, to_mm }) => ({ from: three(from_mm), to: three(to_mm) })),
  };
}

const some = (values: string[]) => values.some((value) => quantity(value) !== 0);

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/** `plan` with its components and rooms where `draft` has them. What the user left as it was stays as the plan wrote it. */
export function withLayout(plan: PlanInput, draft: LayoutDraft): PlanInput {
  const before = layoutDraft(plan);
  const components = (plan.components ?? []).map((one, i) => {
    const { space, at, turn, length } = draft.components[i]!;
    if (same(draft.components[i], before.components[i])) return one;
    const { part, component, held_by } = one;
    return {
      part,
      component,
      ...(space === '' ? {} : { space }),
      ...(some(at) || space === '' ? { at_mm: at.map(quantity) } : {}),
      ...(some(turn) ? { turn_deg: turn.map(quantity) } : {}),
      ...(length.trim() === '' ? {} : { length_mm: quantity(length) }),
      ...(held_by === undefined ? {} : { held_by }),
    };
  });
  const spaces = (plan.spaces ?? []).map((one, i) => {
    const { from, to } = draft.spaces[i]!;
    if (same(draft.spaces[i], before.spaces[i])) return one;
    const { name } = one;
    return { name, from_mm: from.map(quantity), to_mm: to.map(quantity) };
  });
  return { ...plan, ...(components.length > 0 ? { components } : {}), ...(spaces.length > 0 ? { spaces } : {}) };
}

/** What was typed, with `value` wherever the size `name` stands in it: the card's size was taken out. */
export function layoutWithout({ components, spaces }: LayoutDraft, name: string, value: string): LayoutDraft {
  const all = (texts: string[]) => texts.map((text) => inlined(text, name, value));
  return {
    components: components.map(({ space, at, turn, length }) => ({ space, at: all(at), turn: all(turn), length: inlined(length, name, value) })),
    spaces: spaces.map(({ from, to }) => ({ from: all(from), to: all(to) })),
  };
}

/** Whether every field holds something: an empty one is still being typed, but for a length, which a shock has by itself. */
export function isTyped({ components, spaces }: LayoutDraft): boolean {
  const fields = [...components.flatMap(({ at, turn }) => [...at, ...turn]), ...spaces.flatMap(({ from, to }) => [...from, ...to])];
  return fields.every((text) => text.trim() !== '');
}

/** What speaks against the places of a plan: a field that is empty, one the core cannot take, or components that do not go together. */
export type Standing = 'sound' | 'empty' | 'refused' | 'misfit';

/** What the core has to know of `plan` to try its places. Its steps and checks stay out, since the user may be in the middle of one. */
export function trialOf({ parameters, components, spaces }: PlanInput): PlanInput {
  return {
    ...(parameters?.length ? { parameters } : {}),
    ...(components?.length ? { components } : {}),
    ...(spaces?.length ? { spaces } : {}),
    steps: ['Try the places'],
    assertions: [{ id: 'apart', kind: 'no_collisions' }],
  };
}

/** What does not go together where the plan puts it, one line each, the ones without room first. */
export function misfits({ collisions, no_room }: Omit<PlanTried, 'not_compared'>): { key: string; status: 'fail' | 'warn'; label: string; detail: string }[] {
  return [
    ...no_room.map((found) => ({ key: `room ${found.place}`, status: roomStatus(found), label: roomLabel(found), detail: roomDetail(found) })),
    ...collisions.map((found, i) => ({ key: `met ${i}`, status: clashStatus(found), label: clashLabel(found), detail: clashDetail(found) })),
  ];
}
