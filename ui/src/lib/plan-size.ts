// The key sizes of a plan card (F-204). One the user takes out stays a plain
// number in the build, so whatever of the plan used its name gets the number.
import type { InputValue, PlanInput } from './core';

/** `text` with `value` wherever the size `name` stands in it. */
export function inlined(text: string, name: string, value: string): string {
  if (text.trim() === name) return value;
  return text.replace(new RegExp(`(?<![\\w.])${name}(?![\\w.])`, 'g'), () => `(${value})`);
}

/** `plan` without its key size `name`. The places of its components, the spaces and the other sizes keep their numbers. */
export function withoutSize(plan: PlanInput, name: string): PlanInput {
  const taken = plan.parameters?.find((size) => size.name === name);
  if (!taken) return plan;
  const plain = <T extends InputValue>(value: T): T =>
    (typeof value === 'object' && value !== null && 'expr' in value && typeof value.expr === 'string'
      ? { expr: inlined(value.expr, name, taken.value) }
      : value) as T;
  const all = (values: InputValue[]) => values.map(plain);
  return {
    ...plan,
    parameters: (plan.parameters ?? [])
      .filter((size) => size !== taken)
      .map((size) => ({ ...size, value: inlined(size.value, name, taken.value) })),
    ...(plan.components
      ? {
          components: plan.components.map((one) => ({
            ...one,
            ...(one.at_mm ? { at_mm: all(one.at_mm) } : {}),
            ...(one.turn_deg ? { turn_deg: all(one.turn_deg) } : {}),
            ...(one.length_mm === undefined ? {} : { length_mm: plain(one.length_mm) }),
          })),
        }
      : {}),
    ...(plan.spaces ? { spaces: plan.spaces.map((one) => ({ ...one, from_mm: all(one.from_mm), to_mm: all(one.to_mm) })) } : {}),
  };
}

/** Whether the build of `plan` only sets its sizes, so that there may be nothing else to check (F-215): the core's rule. */
export function onlySetsSizes({ parameters = [], tools = [] }: PlanInput): boolean {
  return parameters.length > 0 && tools.length > 0 && tools.every((tool) => tool.split('@')[0] === 'set_parameter');
}
