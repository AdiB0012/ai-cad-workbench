// One bought component in place of another (F-405; docs/architecture.md,
// "Components to build around"): which features the window offers it for, what
// the others of its kind have otherwise, and what changes with it. The core
// decides what follows and measures what no longer fits; this words it.
import { groupText } from './component-text';
import type { ComponentSwaps, EditCall, FeatureView, PartView, PreviewView, Selected, SwapDifference, SwapKind, ToolWarning } from './core';
import type { CoreState } from './core-state.svelte';
import { describeOne, fieldLabel } from './edit/describe';
import { madeBy } from './fits';
import { t } from './i18n/index.svelte';
import { fullName, partName } from './names.svelte';
import { parameterRows, type PreviewRow } from './preview';
import { money } from './slicing';

/** A component that stands in a part: the part, and its feature there. */
export interface Placed {
  part: string;
  feature: string;
}

/** The component features of `part` that take another one: a mirrored part has its original's (F-101). */
export const swappable = (part: PartView): FeatureView[] => (part.follows === undefined ? part.features.filter((f) => f.kind === 'component') : []);

/** The component that is selected: a face of it, its feature, or the whole of a part that is nothing else (F-404). */
export function selectedComponent(core: CoreState, { part, reference }: Selected): Placed | null {
  const held = core.parts.find((p) => p.id === part);
  if (!held) return null;
  const offered = swappable(held);
  const names = reference === null ? [] : 'face' in reference ? [reference.face] : 'edge' in reference ? reference.edge : [];
  const picked = reference !== null && 'feature' in reference ? reference.feature : null;
  const one = held.bought ? offered[0] : offered.find((f) => f.id === picked || names.some((name) => madeBy(f.id, name)));
  return one ? { part, feature: one.id } : null;
}

/** The call that puts the component `to` where another one stands: the same one the assistant makes (AC-23). */
export const swapCall = ({ part, feature }: Placed, to: string): EditCall => ({ tool: 'set_feature', input: { part, id: feature, set: { component: to } } });

/** What a difference is called, such as "Mounting holes". */
export const differenceName = (what: SwapDifference): string => t(what === 'price' ? 'swap.price' : `components.group.${what}`);

/** One thing the new component has otherwise, before and after. */
export interface Difference {
  name: string;
  was: string;
  is: string;
}

const priceOf = ({ price }: SwapKind): string => (price ? money(price) : t('swap.noPrice'));

/** A difference in words. Where the sizes read the same, what belongs to them tells the two apart, such as the circle the holes sit on. */
function difference(was: SwapKind, is: SwapKind, what: SwapDifference): Difference {
  const name = differenceName(what);
  if (what === 'price') return { name, was: priceOf(was), is: priceOf(is) };
  const text = (detail: boolean) => ({ name, was: groupText(was.spec, what, detail), is: groupText(is.spec, what, detail) });
  const short = text(false);
  return what === 'mount' || short.was === short.is ? text(true) : short;
}

/** What `other` has otherwise than the component that is there. */
export const differences = ({ was }: ComponentSwaps, other: ComponentSwaps['others'][number]): Difference[] => other.differs.map((what) => difference(was, other, what));

/** What tells one from another at a glance: its size, its holes, its weight and its price. */
const AT_A_GLANCE: readonly SwapDifference[] = ['envelope', 'span', 'mount', 'eyes', 'hex', 'mass', 'price'];

/** What `other` has otherwise, in the line below its name, such as "Ø42 × 60 mm · 4 × M4, up to 7 mm deep · 330 g". The rest goes by its name alone. */
export function inShort(other: ComponentSwaps['others'][number]): string {
  const shown = other.differs.filter((what) => AT_A_GLANCE.includes(what));
  if (other.differs.length === 0) return t('swap.same');
  if (shown.length === 0) return t('swap.otherThings', { what: other.differs.map(differenceName).join(', ') });
  return shown.map((what) => (what === 'price' ? priceOf(other) : groupText(other.spec, what))).join(' · ');
}

/**
 * What stands at the mounting holes of the component at `at` and so goes
 * where the new one has its own: in its part, or in those beside its places
 * where it is a part of its own (F-404).
 */
function atItsHoles({ parts, places }: Pick<CoreState, 'parts' | 'places'>, at: Placed): Placed[] {
  const held = parts.find((p) => p.id === at.part);
  const names = held?.bought ? places.filter((place) => place.part === at.part).map(({ place }) => place) : [at.feature];
  return parts
    .filter((p) => (held?.bought ? p.id !== at.part : p === held))
    .flatMap((p) =>
      p.features.flatMap(({ id, inputs }) => {
        const { component, item } = (inputs.at ?? {}) as { component?: unknown; item?: unknown };
        return names.includes(String(component)) && item !== 'shaft' && item !== 'middle' ? [{ part: p.id, feature: id }] : [];
      }),
    );
}

/** What changes with the component: what goes to its new holes, where it has `others`, and the values and named parameters that follow it, before and after. The component itself, which the user picked, is left out. */
export function followsRows({ parts, parameters }: Pick<PreviewView, 'parts' | 'parameters'>, at: Placed, core: Pick<CoreState, 'parts' | 'places'>, others: boolean): PreviewRow[] {
  const { part, feature } = at;
  const moves = others ? atItsHoles(core, at).map((one): PreviewRow => ({ label: fullName(one.part, one.feature), before: null, after: null, note: t('swap.moves') })) : [];
  const values = parts.flatMap((changed) =>
    changed.features.flatMap((one): PreviewRow[] => {
      const label = fullName(changed.part, one.id);
      if (one.change !== 'changed') return [{ label, before: null, after: null, note: t(one.change === 'added' ? 'preview.new' : 'preview.removed') }];
      const own = changed.part === part && one.id === feature;
      return one.fields
        .filter(({ field }) => !(own && field === 'component'))
        .map(({ field, before, after }) => {
          const say = (value: typeof before) => (value === null ? null : describeOne(field, value, changed.part));
          return { label: `${label}: ${fieldLabel(field)}`, before: say(before), after: say(after), note: null };
        });
    }),
  );
  return [...moves, ...values, ...parameterRows({ parameters }, t)];
}

/** The parts that a swap rebuilds beside the one that holds it. */
export const othersRebuilt = (preview: PreviewView, { part }: Placed): string[] => preview.meshes.map((mesh) => mesh.part).filter((id) => id !== part).map((id) => partName(id));

/** What of `warnings` says that something no longer fits, or could not be measured. */
export const misfitsIn = (warnings: readonly ToolWarning[]): ToolWarning[] => warnings.filter(({ code }) => code.startsWith('SWAP_') && !NOTES.has(code));

/** The codes that only say what the app did, or left as it is. */
const NOTES = new Set(['SWAP_KEPT', 'SWAP_RESET']);

/** Whether a change of the model can put any of `misfits` right: a size that nobody has measured it cannot. */
export const repairable = (misfits: readonly ToolWarning[]): boolean => misfits.some(({ code }) => code !== 'SWAP_MEASURE' && code !== 'SWAP_UNCHECKED');

/** The component that the last edit put in another one's place, while something does not fit since: what the assistant can repair. */
export function leftBySwap(core: CoreState): { part: string; component: string } | null {
  const { answer } = core;
  const input = answer?.input as { part?: unknown; set?: { component?: unknown } } | undefined;
  if (answer?.tool !== 'set_feature' || !answer.result.ok || typeof input?.set?.component !== 'string') return null;
  return repairable(misfitsIn(answer.result.warnings)) ? { part: String(input.part), component: input.set.component } : null;
}
