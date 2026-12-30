// One component in place of another in the mocked core (F-405), after
// crates/acw-tools/src/swap.rs: the others of its kind with what differs, and
// the holes at its mounting holes, which take the new one's thread. What no
// longer fits takes the real shapes, so a test says what the core found.
import type { KeptComponents } from './mock-components';
import type { MockPrices } from './mock-shopping';
import type { ComponentSpec, ComponentSwaps, ComponentView, FeatureView, PartView, SwapDifference, SwapKind, ToolWarning } from './types';

const SIZES = ['envelope', 'span', 'eyes', 'rod', 'mount', 'shaft', 'bearings', 'boss', 'flange', 'bore', 'hex', 'rim', 'mass'] as const;

/** A group without what says where it comes from, as text to compare. */
const bare = (spec: ComponentSpec, group: (typeof SIZES)[number]): string => {
  const { cite: _cite, measured: _measured, ...sizes } = (spec[group] ?? {}) as Record<string, unknown>;
  return JSON.stringify([sizes, spec.unknown?.some((one) => one === group) ?? false]);
};

const holeAt = (f: FeatureView): { component?: string; item?: string } => (f.inputs.at ?? {}) as { component?: string; item?: string };

/** `component_swaps`, or `null` where the feature places none. */
export function mockSwaps(parts: PartView[], part: string, id: string, library: ComponentView[], kept: KeptComponents, prices: MockPrices): ComponentSwaps | null {
  const feature = parts.find((p) => p.id === part)?.features.find((f) => f.id === id);
  const spec = feature?.kind === 'component' ? kept[String(feature.inputs.component)] : undefined;
  if (!spec) return null;
  const kindOf = ({ category }: ComponentSpec) => (category === 'motor_brushed' ? 'motor_brushless' : category);
  const kind = (of: ComponentSpec): SwapKind => {
    const { price, pack_count = 1 } = prices.items[`component.${of.id}`] ?? {};
    return { id: of.id, spec: of, price: price === undefined ? (of.price ?? null) : { amount: price / pack_count, currency: prices.currency } };
  };
  const was = kind(spec);
  const others = library
    .flatMap((c) => (c.spec && c.id !== spec.id && kindOf(c.spec) === kindOf(spec) ? [kind(c.spec)] : []))
    .map((other) => {
      const differs: SwapDifference[] = SIZES.filter((group) => bare(spec, group) !== bare(other.spec, group));
      if (JSON.stringify(other.price) !== JSON.stringify(was.price)) differs.push('price');
      return { ...other, differs };
    });
  const holes = ({ differs }: { differs: SwapDifference[] }) => Number(differs.some((group) => group === 'mount' || group === 'eyes'));
  return structuredClone({ was, others: others.sort((a, b) => holes(a) - holes(b)) });
}

/** The parts once `id` of `part` is another component: the holes at its mounting holes take its thread, and `null` when it is the one it was. */
export function mockSwapped(before: PartView[], parts: PartView[], part: string, id: string, kept: KeptComponents): PartView[] | null {
  const at = (model: PartView[]) => model.find((p) => p.id === part)?.features.find((f) => f.id === id);
  const [was, is] = [at(before), at(parts)];
  if (is?.kind !== 'component' || was?.inputs.component === is.inputs.component) return null;
  const thread = kept[String(is.inputs.component)]?.mount?.holes[0]?.thread;
  const follows = (f: FeatureView) => f.kind === 'hole' && holeAt(f).component === id && holeAt(f).item !== 'shaft' && typeof f.inputs.size === 'string';
  return parts.map((p) =>
    p.id === part && thread ? { ...p, features: p.features.map((f) => (follows(f) ? { ...f, inputs: { ...f.inputs, size: thread } } : f)) } : p,
  );
}

/** What the core tells the model with the user's question, in short. */
export function mockSwapFacts(part: string, is: string, misfits: ToolWarning[]): string {
  const left = misfits.map(({ code, message }) => `- ${code}: ${message}`);
  return [`[From the app, not typed by the user] The user has just swapped a component of part "${part}" for "${is}".`, 'What no longer fits:', ...left].join('\n');
}
