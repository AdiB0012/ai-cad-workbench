// The mock core's kept versions and variants (F-114, F-209): what
// `crates/acw-app/src/versions.rs` and `crates/acw-tools/src/versions.rs` do,
// in memory and for as long as the project is open.
import type { AlsoDiffers, KeptBecause, VersionsView } from './types';

/** The variants as the model holds them: each design that is not open is in a version. */
export interface MockVariants {
  open: string | null;
  /** The version the original is in while a variant is open. */
  original: string | null;
  variants: Record<string, { name: string; holds: string | null }>;
}

export const NO_VARIANTS: MockVariants = { open: null, original: null, variants: {} };

interface Kept<M> {
  id: string;
  at: string;
  name: string | null;
  reason: KeptBecause;
  variant: { id: string; name: string } | null;
  prints: number[];
  design: M;
  error: string | null;
}

interface HasVariants {
  variants?: MockVariants;
}

/** What a tool of the variants answers: another model, or why not. */
type Proposed<M> = { model: M; measure: Record<string, unknown> } | { field: string; message: string };

/** The versions that hold a design of `variants`. */
const holding = ({ original, variants }: MockVariants): string[] =>
  [original, ...Object.values(variants).map(({ holds }) => holds)].filter((id) => id !== null);

/** Which design is open, and the version `kept` for the one that was. */
function opened(variants: MockVariants, to: string | null, kept: string): MockVariants {
  const next = structuredClone(variants);
  if (next.open === null) next.original = kept;
  else if (next.variants[next.open]) next.variants[next.open]!.holds = kept;
  next.open = to;
  if (to === null) next.original = null;
  else next.variants[to]!.holds = null;
  return next;
}

export class MockVersions<M extends HasVariants> {
  /** Oldest first. */
  private kept: Kept<M>[] = [];
  private count = 0;
  /** The version that is held against the project. */
  comparing: { id: string; also: AlsoDiffers[] } | null = null;
  /** For a test: the project folder takes no new version. */
  full = false;

  /**
   * `key` tells two designs apart, `onto` puts a kept design in the place of
   * the one of a model, and `also` says what of the whole project differs.
   */
  constructor(
    private readonly model: { key: (model: M) => string; onto: (now: M, design: M) => M; also: (now: M, then: M) => AlsoDiffers[] },
  ) {}

  open(): void {
    this.kept = [];
    this.comparing = null;
  }

  /** Keeps `model`, or answers `null` where the folder takes nothing. */
  keep(model: M, reason: KeptBecause, name: string | null = null): { id: string; at: string } | null {
    if (this.full) return null;
    this.count += 1;
    const at = new Date(Date.parse('2026-12-22T10:00:00Z') + this.count * 60_000).toISOString().replace('.000', '');
    const id = at.replaceAll(':', '-');
    const { open, variants } = model.variants ?? NO_VARIANTS;
    const variant = open === null ? null : { id: open, name: variants[open]!.name };
    this.kept.push({ id, at, name, reason, variant, prints: [], design: structuredClone(model), error: null });
    return { id, at };
  }

  private holds(model: M): Kept<M> | undefined {
    const key = this.model.key(model);
    return [...this.kept].reverse().find((version) => this.model.key(version.design) === key);
  }

  /** Keeps `model` unless a version holds it already; `false` where that fails. */
  keepNew(model: M, reason: KeptBecause): boolean {
    return this.holds(model) !== undefined || this.keep(model, reason) !== null;
  }

  /** Notes the prints that were made of `model`. */
  printed(model: M, prints: number[]): void {
    this.holds(model)?.prints.push(...prints);
  }

  rename(id: string, name: string): boolean {
    const version = this.kept.find((one) => one.id === id);
    if (version) version.name = name;
    return version !== undefined;
  }

  delete(id: string): void {
    this.kept = this.kept.filter((version) => version.id !== id);
  }

  /** `now` with the design of the version `id`, or `null` when nobody can read that one. */
  design(id: string, now: M): M | null {
    const version = this.kept.find((one) => one.id === id && one.error === null);
    return version ? this.model.onto(now, structuredClone(version.design)) : null;
  }

  /** Makes the file of the version `id` one that nobody can read. */
  break(id: string, error: string): void {
    const version = this.kept.find((one) => one.id === id);
    if (version) version.error = error;
  }

  compare(id: string, now: M, then: M): void {
    this.comparing = { id, also: this.model.also(now, then) };
  }

  /** `start_variant`, `open_variant` and `change_variant`, on `now`, whose design a version holds. */
  propose(tool: string, args: Record<string, unknown>, now: M): Proposed<M> {
    const variants = structuredClone(now.variants ?? NO_VARIANTS);
    const named = typeof args.name === 'string' ? args.name : null;
    const taken = (id: string | null) =>
      named !== null &&
      (named.toLowerCase() === 'original' || Object.entries(variants.variants).some(([key, { name }]) => key !== id && name.toLowerCase() === named.toLowerCase()));
    const variant = typeof args.variant === 'string' ? args.variant : null;
    if (tool === 'change_variant') {
      const found = variants.variants[variant ?? ''];
      if (!found) return { field: 'variant', message: 'the project has no such variant' };
      if (taken(variant)) return { field: 'name', message: 'the project has a variant of that name' };
      const was = found.name;
      if (named !== null) found.name = named;
      else if (variants.open === variant) return { field: 'variant', message: 'it is open: open another one first' };
      else delete variants.variants[variant!];
      return { model: { ...now, variants }, measure: { was, ...(named === null ? {} : { name: named }) } };
    }
    const kept = this.holds(now)?.id;
    if (kept === undefined) return { field: 'variant', message: 'no version holds the project as it is, so it cannot be left' };
    if (tool === 'start_variant') {
      if (named === null || taken(null)) return { field: 'name', message: 'the project has a variant of that name' };
      const from = typeof args.from === 'string' ? args.from : kept;
      const design = this.design(from, now);
      if (!design) return { field: 'from', message: 'the version is not there' };
      const words = named.toLowerCase().replace(/[^a-z0-9]+/g, '_').replace(/^_|_$/g, '') || 'variant';
      let id = words;
      for (let n = 2; id in variants.variants; n += 1) id = `${words}_${n}`;
      variants.variants[id] = { name: named, holds: from };
      return { model: { ...design, variants: opened(variants, id, kept) }, measure: { variant: id, from, kept } };
    }
    if (variant === variants.open) return { field: 'variant', message: 'it is open already' };
    const version = variant === null ? variants.original : variants.variants[variant]?.holds;
    if (!version) return { field: 'variant', message: 'the project has no such variant' };
    const design = this.design(version, now);
    if (!design) return { field: 'variant', message: 'the version is not there' };
    return { model: { ...design, variants: opened(variants, variant, kept) }, measure: { ...(variant === null ? {} : { variant }), version, kept } };
  }

  /** The slice: `reach` are the variants undo and redo would bring back, and `names` what each print's part was called. */
  view(now: M, reach: MockVariants[], names: Map<number, string>): VersionsView {
    const { open, original, variants } = now.variants ?? NO_VARIANTS;
    const held = new Set(holding(now.variants ?? NO_VARIANTS));
    const undo = new Set(reach.flatMap(holding));
    const key = this.model.key(now);
    const named = Object.entries(variants).sort(([, a], [, b]) => (a.name.toLowerCase() < b.name.toLowerCase() ? -1 : 1));
    return {
      variants:
        named.length === 0
          ? []
          : [
              { id: null, name: null, open: open === null, version: original },
              ...named.map(([id, { name, holds }]) => ({ id, name, open: open === id, version: holds })),
            ],
      versions: [...this.kept].reverse().map(({ id, at, name, reason, variant, prints, design, error }) => {
        const holder = held.has(id) ? ('variant' as const) : undo.has(id) ? ('undo' as const) : null;
        if (error !== null) return { id, at: null, name: null, reason: null, variant: null, printed: [], same: false, held: holder, error };
        return {
          id,
          at,
          name,
          reason,
          variant: variant && (variants[variant.id]?.name ?? variant.name),
          printed: [...new Set(prints.flatMap((print) => names.get(print) ?? []))],
          same: this.model.key(design) === key,
          held: holder,
          error,
        };
      }),
      comparing: this.comparing && { ...this.comparing },
    };
  }
}
