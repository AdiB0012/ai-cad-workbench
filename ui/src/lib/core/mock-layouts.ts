// The mocked core's layouts to start from (F-413): what the dialog of a new
// project offers, and the project that starts from one. The layouts are the
// core's own, as `crates/acw-tools/tests/layouts.rs` keeps them. The mocked
// core checks the sizes of a rule and where the components stand; that two
// elements are far enough apart, and that gears mesh, is the core's to tell.
import type { MockLayout } from './mock-assembly';
import recorded from './mock-layouts.json';
import { namesIn, resolve } from './mock-model';
import type { BesideView, Failure, InputValue, LayoutOffer, LayoutView, OfferedLayouts, ParameterView, PartView, ProjectPlan, Published, RuleChange, RuleMiss, SlotView, TextLanguage } from './types';

/** One thing a rule checks, as layout.json keeps it. */
type Check =
  | { kind: 'size'; value: string; least?: string; most?: string }
  | { kind: 'stands'; slot: string }
  | { kind: 'apart' | 'mesh'; [field: string]: unknown };

/** The fields of a check that hold a size. */
const SIZES = ['value', 'least', 'most', 'module', 'pinion_teeth', 'gear_teeth'];

/** How far past a bound a size may lie, as in the core: rounding. */
const SLACK_MM = 1e-6;

/** The layout a project started from, as layout.json keeps it. */
export interface MockStart {
  name: string;
  slots: Omit<SlotView, 'component' | 'brought_by' | 'beside' | 'moved'>[];
  rules: { id: string; text: string; checks: Check[]; left?: string }[];
  sources: Published[];
}

interface Recorded {
  offers: Record<TextLanguage, LayoutOffer[]>;
  /** By the id of the layout. */
  started: Record<
    string,
    {
      one_to: number;
      parameters: { name: string; expression: string; value: string }[];
      skeleton: Record<string, Record<string, InputValue>>;
      interfaces: Record<string, Record<string, InputValue>>;
      plan: ProjectPlan;
      layout: MockStart;
    }
  >;
}
const { offers, started } = recorded as unknown as Recorded;

/** What the rules are worked out in. */
interface Within {
  parts: PartView[];
  parameters: ParameterView[];
  layout?: MockLayout;
}

export const mockOffers = (language: TextLanguage): LayoutOffer[] => structuredClone(offers[language]);

/** A file the user picks for a layout of their own: what the app's layout has, under another id and name. */
export type MockLayoutFile = Pick<LayoutOffer, 'id' | 'name'>;

/** The user's own layouts, as `crates/acw-app/src/own_layouts.rs` keeps them. */
export class MockOwnLayouts {
  /** What the next pick in the system's file picker returns: a layout, why it is none, or `null` for a cancelled dialog. */
  picks: MockLayoutFile | Failure | null = null;
  /** The files in the folder that no project can start from. */
  unusable: OfferedLayouts['unusable'] = [];
  private kept: { file: string; id: string; name: string }[] = [];

  offered(language: TextLanguage): OfferedLayouts {
    const builtin = mockOffers(language);
    const own = this.kept.map((one) => ({ ...structuredClone(builtin[0]!), ...one, sources: [] }));
    return { layouts: [...builtin.map((offer) => ({ ...offer, file: null })), ...own], unusable: structuredClone(this.unusable) };
  }

  /** The id of the layout the user picked; one with the id of another takes its place. */
  add(): string | Failure | null {
    const picked = this.picks;
    if (picked === null || 'code' in picked) return picked;
    this.kept = [...this.kept.filter((one) => one.id !== picked.id), { ...picked, file: `layout_${picked.id}.toml` }];
    return picked.id;
  }

  remove(file: string): Failure | null {
    const others = <T extends { file: string }>(all: T[]) => all.filter((one) => one.file !== file);
    const [kept, unusable] = [others(this.kept), others(this.unusable)];
    if (kept.length + unusable.length === this.kept.length + this.unusable.length) return { code: 'layout_unknown', detail: `no layout file is called "${file}"` };
    [this.kept, this.unusable] = [kept, unusable];
    return null;
  }

  /** The layout of the app that a start from `id` brings in. */
  startsFrom(id: string): string {
    return this.kept.some((one) => one.id === id) ? offers.en[0]!.id : id;
  }
}

/** What a project that starts from `layout` holds, or `null` when there is no such layout. Its texts are the English ones. */
export function mockStarted(layout: string): { one_to: number; parameters: Pick<ParameterView, 'name' | 'expression' | 'value'>[]; layout: MockLayout; plan: ProjectPlan; start: MockStart } | null {
  if (!Object.hasOwn(started, layout)) return null;
  const { one_to, parameters, skeleton, interfaces, plan, layout: start } = structuredClone(started[layout]!);
  const entries = (all: Record<string, Record<string, InputValue>>) => Object.fromEntries(Object.entries(all).map(([name, input]) => [name, { input, intent: null }]));
  return {
    one_to,
    parameters,
    layout: { skeleton: entries(skeleton), interfaces: entries(interfaces), places: {} },
    plan,
    start,
  };
}

/** Why `check` does not hold, as far as the mocked core looks. */
function missOf(check: Check, { slots }: MockStart, { parameters, layout }: Within): RuleMiss | null {
  if (check.kind === 'size') {
    const { value, least, most } = check;
    const mm = (expr: string | undefined) => (expr === undefined ? undefined : resolve({ expr }, parameters));
    const [is_mm, least_mm, most_mm] = [mm(value), mm(least), mm(most)];
    if (is_mm == null || least_mm === null || most_mm === null) return { why: 'unreadable', message: `${value} does not evaluate` };
    const holds = (least_mm === undefined || is_mm >= least_mm - SLACK_MM) && (most_mm === undefined || is_mm <= most_mm + SLACK_MM);
    return holds ? null : { why: 'out', is_mm, ...(least_mm !== undefined && { least_mm }), ...(most_mm !== undefined && { most_mm }) };
  }
  if (check.kind !== 'stands') return null;
  const slot = slots.find((one) => one.id === check.slot)!;
  const place = layout?.places[String(slot.input.part)];
  return place && JSON.stringify(place.input.on) !== JSON.stringify(slot.input.on) ? { why: 'elsewhere', slot: slot.id } : null;
}

/** What `rule` misses. One the user let go of misses nothing. */
const missing = (rule: MockStart['rules'][number], start: MockStart, within: Within): RuleMiss | null =>
  rule.left === undefined ? (rule.checks.map((check) => missOf(check, start, within)).find((miss) => miss !== null) ?? null) : null;

/** The layout slice (F-413). */
export function mockLayoutView(start: MockStart | null, within: Within): LayoutView | null {
  if (!start) return null;
  const placed = Object.keys(within.layout?.places ?? {});
  const parts = within.parts.filter((part) => placed.includes(part.id));
  const component = (feature: PartView['features'][number] | undefined) => (feature?.inputs.component as string | undefined) ?? null;
  const holds = ({ input }: Pick<SlotView, 'input'>): Pick<SlotView, 'component' | 'brought_by' | 'beside' | 'moved'> => {
    const id = String(input.part);
    const alone = component(parts.find((part) => part.id === id)?.features.find((f) => f.kind === 'component'));
    // Where a component lies in a part is the core's to tell: here one that is called as the slot is in it.
    const brings = (part: PartView) => part.features.find((f) => f.kind === 'component' && f.id === id);
    const part = alone === null ? parts.find((p) => p.id !== id && brings(p)) : undefined;
    if (!part) return { component: alone, brought_by: null, beside: null, moved: alone === null ? null : apart(within.layout?.places[id]?.input, input) };
    const [held, why] = [component(brings(part)), besideOf(part, id)];
    return why && held !== null ? { component: null, brought_by: null, beside: { component: held, part: part.id, ...why }, moved: null } : { component: held, brought_by: part.id, beside: null, moved: null };
  };
  /** Why the component `id` of `part` stands beside its slot, told by what the part was given alone: a face it lies on, an offset, a turn. */
  const besideOf = (part: PartView, id: string): Pick<BesideView, 'why' | 'off_mm'> | null => {
    const on = part.features.find((f) => f.id === id)?.inputs.on as { face?: string } | undefined;
    return on?.face !== undefined ? { why: 'unseen' } : apart(within.layout?.places[part.id]?.input, {});
  };
  /** How the place `is` differs from the one it `should` be, told by the turn and the offset alone. */
  const apart = (is: Record<string, InputValue> | undefined, should: Record<string, InputValue>): Pick<BesideView, 'why' | 'off_mm'> | null => {
    if (JSON.stringify(is?.turn_deg) !== JSON.stringify(should.turn_deg)) return { why: 'turned' };
    const [here, there] = [is, should].map((place) => [0, 1, 2].map((axis) => resolve(((place?.offset_mm as InputValue[] | undefined)?.[axis] ?? 0) as Parameters<typeof resolve>[0], within.parameters) ?? 0));
    const off_mm = Math.hypot(...here!.map((along, axis) => along - there![axis]!));
    return off_mm > 0 ? { why: 'off', off_mm } : null;
  };
  return {
    name: start.name,
    slots: start.slots.map((slot) => ({ ...slot, ...holds(slot) })),
    rules: start.rules.map((rule) => ({ id: rule.id, text: rule.text, miss: missing(rule, start, within), left: rule.left ?? null })),
    sources: start.sources,
  };
}

/** The rules that held in `was`, or were let go of there, and do not hold in `now`, by their ids. */
export function brokenRules(was: Within & { start?: MockStart | null }, now: Within & { start?: MockStart | null }): string[] {
  const missed = ({ start, ...within }: typeof was) => (start?.rules ?? []).filter((rule) => missing(rule, start!, within) !== null).map((rule) => rule.id);
  const before = missed(was);
  return missed(now).filter((rule) => !before.includes(rule));
}

/** The rules that use the parameter `name` in a size. */
export function rulesUsing(start: MockStart | null | undefined, name: string): string[] {
  const names = (check: Check) => Object.entries(check).flatMap(([field, value]) => (SIZES.includes(field) && typeof value === 'string' ? namesIn({ expr: value }) : []));
  return (start?.rules ?? []).filter((rule) => rule.checks.some((check) => names(check).includes(name))).map((rule) => rule.id).sort();
}

/** The rules once the parameter `from` is called `to`. */
export function renamedRules(start: MockStart, from: string, to: string): MockStart {
  const renamed = (check: Check) =>
    Object.fromEntries(Object.entries(check).map(([field, value]) => [field, SIZES.includes(field) && typeof value === 'string' ? value.replace(new RegExp(`\\b${from}\\b`, 'g'), to) : value])) as Check;
  return { ...start, rules: start.rules.map((rule) => ({ ...rule, checks: rule.checks.map(renamed) })) };
}

/** `set_layout_rule@1`: the layout with the rule let go of or taken up again, or why it is refused. */
export function mockSetRule(args: Record<string, unknown>, start: MockStart | null): { start: MockStart; measure: Record<string, unknown> } | { message: string; field: string } {
  const rule = start?.rules.find((one) => one.id === args.rule);
  if (!start || !rule) return { message: `the layout has no rule ${JSON.stringify(args.rule)}`, field: 'rule' };
  const keep = args.keep === true;
  if (!keep && typeof args.why !== 'string') return { message: 'say why the project leaves this rule', field: 'why' };
  const { left: _, ...kept } = rule;
  const next = keep ? kept : { ...kept, left: String(args.why) };
  return {
    start: { ...start, rules: start.rules.map((one) => (one === rule ? next : one)) },
    measure: { rule: rule.id, text: rule.text, kept: keep },
  };
}

/** The rules that `after` lets go of or takes up again (F-205). */
export function mockRuleChanges(before: MockStart | null, after: MockStart | null): RuleChange[] {
  return (after?.rules ?? []).flatMap((rule) => {
    const was = before?.rules.find((one) => one.id === rule.id);
    if (!was || (was.left === undefined) === (rule.left === undefined)) return [];
    return [{ rule: rule.id, text: rule.text, why: rule.left ?? null }];
  });
}
