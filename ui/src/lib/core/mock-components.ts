// The mocked core's component library (F-400, F-402). The built-in
// components are the core's own, written to `mock-components.json` by a test
// in `crates/acw-app/tests/components.rs` that fails when the two differ.
// The rest mirrors crates/acw-app/src/components.rs and the edit rule of
// crates/acw-rules/src/component/edit.rs, so the UI can be tried and tested
// without the app. It knows a few of the core's rules, enough to refuse.
import BUILT_IN_VIEW from './mock-components.json';
import { newId, same } from './mock-materials';
import type {
  ComponentDraft,
  ComponentSize,
  ComponentSpec,
  ComponentsView,
  ComponentView,
  Failure,
  Provenance,
  Unmeasured,
} from './types';

const BUILT_IN = (BUILT_IN_VIEW as unknown as ComponentsView).components;

/** The groups that say where they come from, and which of them are sizes. */
const SIZES: ComponentSize[] = ['envelope', 'flange', 'boss', 'shaft', 'bore', 'mount'];
const GROUPS = [...SIZES, 'keep_out', 'mass', 'electrical'] as const;

const titleOf = (spec: ComponentDraft) => `${spec.maker ?? ''} ${spec.model}`.trim();

/** A group's values alone. */
function bare(group: Provenance): object {
  const { cite: _cite, measured: _measured, ...values } = group;
  return values;
}

/** `draft` as the component `id`, with the sources of the values that are still the published ones. */
function edited(id: string, from: ComponentSpec[], draft: ComponentDraft): ComponentSpec {
  const spec: ComponentSpec = {
    schema_version: 1,
    id,
    maker: (draft.maker ?? '').trim(),
    model: draft.model.trim(),
    category: draft.category,
    envelope: draft.envelope,
  };
  if (spec.maker === '') delete spec.maker;
  if (draft.note?.trim()) spec.note = draft.note.trim();
  if (draft.license?.trim()) spec.license = draft.license.trim();
  if (draft.unknown?.length) spec.unknown = draft.unknown;
  const siblings = from.filter((c) => (c.maker ?? '') === (spec.maker ?? '') && c.model === spec.model);
  const sources: NonNullable<ComponentSpec['sources']> = {};
  for (const name of GROUPS) {
    const group = draft[name];
    if (!group) continue;
    const kept: Provenance = { ...bare(group) };
    if (group.measured) kept.measured = true;
    const twin = siblings.find((c) => c[name]?.cite?.length && same(bare(c[name]), bare(group)));
    if (twin) {
      kept.cite = twin[name]!.cite;
      for (const key of kept.cite!) sources[key] = twin.sources![key]!;
    }
    Object.assign(spec, { [name]: kept });
  }
  if (draft.price) spec.price = draft.price;
  if (Object.keys(sources).length > 0) spec.sources = sources;
  return spec;
}

function unmeasured(spec: ComponentSpec): Unmeasured[] {
  return SIZES.flatMap((size): Unmeasured[] => {
    if (size !== 'envelope' && spec.unknown?.includes(size)) return [{ size, basis: 'unknown' }];
    const group = spec[size];
    if (!group || group.measured) return [];
    return [{ size, basis: group.cite?.length ? 'published' : 'typed' }];
  });
}

/** Why the core would refuse `spec`: the rules a window test can break. */
function invalid(spec: ComponentSpec): string | null {
  if (spec.model === '') return 'model must not be empty';
  for (const name of GROUPS) {
    for (const [key, value] of Object.entries(spec[name] ?? {})) {
      if (typeof value === 'number' && value <= 0 && key !== 'offset_mm') {
        return `${name}.${key} ${value} must be a number above zero`;
      }
    }
  }
  if (spec.mount && spec.mount.holes.length === 0) return 'mount needs 1 to 6 groups of holes';
  if (spec.electrical && Object.keys(bare(spec.electrical)).length === 0) return 'electrical holds no value';
  return null;
}

/** The mocked library database's components. */
export class MockComponents {
  private readonly rows = new Map<string, ComponentSpec>();
  private closed: Failure | null = null;

  /** Closes the library with `failure`, or opens it again with `null`. */
  close(failure: Failure | null): void {
    this.closed = failure;
  }

  private entries(): ComponentView[] {
    const rows = this.closed ? new Map<string, ComponentSpec>() : this.rows;
    const view = (spec: ComponentSpec, origin: ComponentView['origin']): ComponentView => ({
      id: spec.id,
      origin,
      spec,
      unmeasured: unmeasured(spec),
      error: null,
    });
    const builtIn = BUILT_IN.map((c) => {
      const edit = rows.get(c.id);
      return edit ? view(edit, 'edited') : c;
    });
    const added = [...rows.values()]
      .filter((spec) => !BUILT_IN.some((c) => c.id === spec.id))
      .sort((a, b) => titleOf(a).toLowerCase().localeCompare(titleOf(b).toLowerCase()) || a.id.localeCompare(b.id))
      .map((spec) => view(spec, 'added'));
    return [...builtIn, ...added];
  }

  view(): ComponentsView {
    return structuredClone({ components: this.entries(), editable: this.closed === null, error: this.closed });
  }

  /** Saves the user's spec of `id`, or adds one without an id; answers its id, or why not. */
  save(id: string | null, draft: ComponentDraft): string | Failure {
    if (this.closed) return this.unavailable(this.closed);
    const entries = this.entries();
    const entry = entries.find((e) => e.id === id);
    if (id !== null && !entry) return { code: 'component_unknown', detail: `no component has the id "${id}"` };
    const builtIn = BUILT_IN.find((c) => c.id === id)?.spec ?? null;
    const at = id ?? newId(titleOf(draft), (taken) => entries.some((e) => e.id === taken), 'component');
    const from = [entry?.spec, builtIn].filter((s): s is ComponentSpec => !!s);
    const spec = edited(at, from, structuredClone(draft));
    const bad = invalid(spec);
    if (bad) return { code: 'component_invalid', detail: `component ${at}: ${bad}` };
    if (builtIn && same(builtIn, spec)) {
      this.rows.delete(at);
    } else {
      this.rows.set(at, spec);
    }
    return at;
  }

  /** Removes the user's edit or added component `id`; answers why not, or `null`. */
  remove(id: string): Failure | null {
    if (this.closed) return this.unavailable(this.closed);
    const entry = this.entries().find((e) => e.id === id);
    if (!entry) return { code: 'component_unknown', detail: `no component has the id "${id}"` };
    if (entry.origin === 'built_in') {
      return { code: 'component_builtin', detail: `${id} is a built-in component without an edit` };
    }
    this.rows.delete(id);
    return null;
  }

  private unavailable(why: Failure): Failure {
    return { code: 'library_unavailable', detail: `the library database cannot keep components: ${why.detail}` };
  }
}
