// Guided recovery as the mocked core does it (F-214), after
// crates/acw-tools/src/recovery.rs: the fixes for a feature that fails, each
// tried on the mocked model. The mock knows two kinds, a smaller size and
// removing the feature; src/lib/fixes.test.ts covers the wording of the
// others, and crates/acw-app/tests/recovery.rs the search on the real kernel.
import { brokenInput } from './mock-model';
import type { Laid } from './mock-orientation';
import type {
  CheckResult,
  FeaturePlace,
  FeatureView,
  Fix,
  InputValue,
  MadeFor,
  OrientationWay,
  ParameterView,
  PartView,
  ToolError,
} from './types';

/** The parts, the parameters and the project's default target, as the mocked core keeps a model. */
interface Model {
  parts: PartView[];
  parameters: ParameterView[];
  made_for: MadeFor | null;
  laid?: Record<string, Laid>;
}

/** A change the mocked core refused: the call, and the model it would have made. */
export interface MockRefused {
  tool: string;
  input: Record<string, unknown>;
  after: Model;
}

/** A fix, and the model it makes. */
export interface MockFix {
  fix: Fix;
  model: Model;
}

/** How far from the last good size to the refused one a fix goes: the first that builds is offered. */
const STEPS = [0.5, 0.25, 0.1];

/** Whether `feature` names feature `id` in its inputs, as `id` or `id.face`. */
export function uses(feature: FeatureView, id: string): boolean {
  const named = (value: InputValue): boolean =>
    typeof value === 'string'
      ? value === id || value.startsWith(`${id}.`)
      : typeof value === 'object' && value !== null && Object.values(value).some(named);
  return Object.entries(feature.inputs).some(([field, value]) => field !== 'id' && named(value));
}

function builds(model: Model): boolean {
  return model.parts.every((part) => brokenInput(part, model.parameters) === null);
}

function withFeatures(model: Model, part: string, change: (features: FeatureView[]) => FeatureView[]): Model {
  return { ...model, parts: model.parts.map((p) => (p.id === part ? { ...p, features: change(p.features) } : p)) };
}

function inputOf(model: Model, place: FeaturePlace, field: string): InputValue | undefined {
  return model.parts.find((p) => p.id === place.part)?.features.find((f) => f.id === place.feature)?.inputs[field];
}

/**
 * The fixes for `error` on `model`, the last good state, or on a part that
 * did not rebuild when its project opened, without a `refused` change.
 */
export function mockFixes(error: ToolError, model: Model, refused: MockRefused | null): MockFix[] {
  const { part, feature, field } = error;
  if (!part || !feature || !field) return [];
  const place: FeaturePlace = { part, feature };
  const failed = refused?.after ?? model;
  // Whether the change was to the feature that fails: a fix of it corrects
  // the change, and removing the feature makes the change pointless.
  const own = refused?.tool === 'set_feature' && refused.input.part === part && refused.input.id === feature;
  const found: MockFix[] = [];

  const was = inputOf(failed, place, field);
  const good = refused ? inputOf(model, place, field) : 0;
  if (typeof was === 'number' && was > 0) {
    const from = typeof good === 'number' && good < was ? good : 0;
    for (const step of STEPS) {
      const value = Math.round((from + (was - from) * step) * 10) / 10;
      const smaller = withFeatures(failed, part, (features) =>
        features.map((f) => (f.id === feature ? { ...f, inputs: { ...f.inputs, [field]: value } } : f)),
      );
      if (value > from && builds(smaller)) {
        const size = { ...place, field: field.replace(/_mm$/, ''), was_mm: was, value_mm: value };
        const change = refused ? (own ? 'corrected' : 'kept') : null;
        found.push({ fix: { kind: 'smaller', sizes: [size], change }, model: smaller });
        break;
      }
    }
  }

  // The feature goes with the ones that stand on it.
  const features = failed.parts.find((p) => p.id === part)?.features ?? [];
  const gone = [feature];
  for (const f of features) {
    if (!gone.includes(f.id) && gone.some((id) => uses(f, id))) gone.push(f.id);
  }
  const without = withFeatures(failed, part, (all) => all.filter((f) => !gone.includes(f.id)));
  if (builds(without)) {
    const change = refused ? (own ? 'dropped' : 'kept') : null;
    found.push({ fix: { kind: 'remove', features: gone.map((id) => ({ part, feature: id })), change }, model: without });
  }
  return found;
}

/**
 * The fixes for what a print check found at `part` of `model` (F-505). The
 * mock knows a roof for a hole on its side and turning the part, whose
 * `ways` the orientation gives; none of them when a test wrote the finding
 * itself. crates/acw-app/tests/print_fixes.rs has every kind on the real
 * kernel.
 */
export function mockFindingFixes(part: string, result: CheckResult, model: Model, ways: OrientationWay[]): MockFix[] {
  const passed = { check: result.check, status: 'pass' as const, faces: [] };
  const found: MockFix[] = [];
  if (result.check === 'horizontal_hole') {
    const named = new Set((result.faces ?? []).map((face) => face.split(/[.[]/)[0]!));
    const holes = (model.parts.find((p) => p.id === part)?.features ?? [])
      .filter((f) => f.kind === 'hole' && named.has(f.id))
      .map((f) => f.id);
    for (const shape of holes.length > 0 ? (['teardrop', 'flat'] as const) : []) {
      const roof = { shape, toward_deg: 90 };
      const closed = withFeatures(model, part, (features) =>
        features.map((f) => (holes.includes(f.id) ? { ...f, inputs: { ...f.inputs, roof } } : f)),
      );
      found.push({ fix: { kind: 'roof', holes, shape, result: { ...passed, limit_mm: result.limit_mm } }, model: closed });
    }
  }
  const way = ways.find((w) => !w.chosen && w.fits && w.holds && w.face !== null && w.overhang_deg <= (result.limit_deg ?? 45));
  if (way?.face) {
    const laid = { ...model.laid, [part]: { ...model.laid?.[part], face: way.face, up: undefined } };
    found.push({
      fix: { kind: 'turn', face: way.face, result: { ...passed, angle_deg: way.overhang_deg, limit_deg: result.limit_deg } },
      model: { ...model, laid },
    });
  }
  return found;
}
