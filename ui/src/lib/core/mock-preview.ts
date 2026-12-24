// The preview slice as the mocked core makes it (F-205), after
// crates/acw-app/src/preview.rs: the staged model compared with the
// committed one. The mock keeps no part field but how the part lies, has no
// tool that sets an alias or moves a feature, and its lofts never swing out,
// so its preview has no such rows; src/lib/preview.test.ts covers their
// wording.
// Its skeleton and places come from ./mock-assembly, its plates from
// ./mock-plate.
import { mockWeight } from './mock-mass';
import type { MockBox } from './mock-mesh';
import { evaluated, volume } from './mock-model';
import { mockLies, type Laid } from './mock-orientation';
import { mockTargetChanges } from './mock-targets';
import type {
  FeatureChange,
  FieldChange,
  InputValue,
  MadeFor,
  MaterialsView,
  Measured,
  ParameterChange,
  ParameterView,
  PartChange,
  PartMesh,
  PartView,
  PreviewView,
} from './types';

/** The parts and parameters, as the mocked core keeps a model. */
interface Model {
  parts: PartView[];
  parameters: ParameterView[];
  /** The project's default target (F-800). */
  made_for: MadeFor | null;
  /** How each part was laid on the plate (F-506). */
  laid?: Record<string, Laid>;
}

/**
 * What the change from `committed` to `staged` alters. `ghost` is the
 * staged model's meshes; as in the core, the ghost keeps the parts whose
 * rebuild would change, also when their mesh stays, as with a new sketch.
 * `boxes` and `stagedBoxes` are the boxes the meshes were made from.
 */
export function mockPreview(
  committed: Model & { meshes: PartMesh[] },
  staged: Model,
  ghost: PartMesh[],
  boxes: Map<string, MockBox>,
  stagedBoxes: Map<string, MockBox>,
  materials: MaterialsView,
): Omit<PreviewView, 'skeleton' | 'places' | 'plates'> {
  const handles = (mesh: PartMesh | undefined) => JSON.stringify(mesh?.bodies.map((b) => b.handle) ?? null);
  const partOf = (model: Model, id: string) => model.parts.find((p) => p.id === id);
  const altered = (id: string) => {
    const now = partOf(staged, id);
    return now !== undefined && featureChanges(partOf(committed, id), now).length > 0;
  };
  const meshes = ghost.filter(
    (mesh) => handles(mesh) !== handles(committed.meshes.find((m) => m.part === mesh.part)) || altered(mesh.part),
  );
  const rebuilt = new Set(meshes.map((m) => m.part));
  const parts: PartChange[] = [];
  const removed = committed.parts.filter((p) => !staged.parts.some((s) => s.id === p.id));
  for (const part of [...staged.parts, ...removed]) {
    const was = committed.parts.find((p) => p.id === part.id);
    const now = staged.parts.find((p) => p.id === part.id);
    const features = now ? featureChanges(was, now) : [];
    const before = was ? measured(boxes.get(part.id), was, committed.parameters, materials) : null;
    const after = now ? measured(stagedBoxes.get(part.id), now, staged.parameters, materials) : null;
    // A new target, such as another material, changes the mass alone (F-600).
    const reweighed = JSON.stringify(before?.weight ?? null) !== JSON.stringify(after?.weight ?? null);
    const [stood, lies] = [liesOn(committed, part.id), liesOn(staged, part.id)];
    const fields: FieldChange[] = stood === lies ? [] : [{ field: 'orientation.lies', before: stood, after: lies }];
    if (!rebuilt.has(part.id) && features.length === 0 && fields.length === 0 && !reweighed && was && now) continue;
    parts.push({
      part: part.id,
      change: !was ? 'added' : !now ? 'removed' : 'changed',
      fields: was && now ? fields : [],
      features,
      before,
      after,
    });
  }
  return {
    parameters: parameterChanges(committed.parameters, staged.parameters),
    targets: mockTargetChanges(committed, staged),
    parts,
    swings: [],
    meshes,
  };
}

/** The face the part lies on, or the direction that points up, as the core's `orientation.lies` says it. */
function liesOn(model: Model, id: string): string {
  const { face, up } = mockLies(model.laid?.[id]);
  return face ?? up ?? '';
}

function measured(box: MockBox | undefined, part: PartView, parameters: ParameterView[], materials: MaterialsView): Measured | null {
  if (!box) return null;
  const solid = volume(part, parameters);
  return {
    size_mm: [box.max[0] - box.min[0], box.max[1] - box.min[1], box.max[2] - box.min[2]],
    volume_mm3: solid,
    // Each side weighs for the target of its own model (F-600).
    weight: mockWeight(part, solid, box, materials),
  };
}

function parameterChanges(before: ParameterView[], after: ParameterView[]): ParameterChange[] {
  const [was, now] = [evaluated(before), evaluated(after)];
  const names = [...new Set([...was, ...now].map((p) => p.name))].sort();
  return names.flatMap((name) => {
    const valued = (list: ParameterView[]) => {
      const p = list.find((q) => q.name === name);
      return p ? { expression: p.expression, value: p.value } : null;
    };
    const [a, b] = [valued(was), valued(now)];
    return JSON.stringify(a) === JSON.stringify(b) ? [] : [{ name, before: a, after: b }];
  });
}

function featureChanges(was: PartView | undefined, now: PartView): FeatureChange[] {
  const changes: FeatureChange[] = [];
  for (const feature of now.features) {
    const old = was?.features.find((f) => f.id === feature.id);
    if (!old) {
      changes.push({ id: feature.id, kind: feature.kind, change: 'added', moved: false, fields: [] });
      continue;
    }
    const fields: FieldChange[] = [];
    if (old.suppressed !== feature.suppressed) {
      fields.push({ field: 'suppressed', before: old.suppressed, after: feature.suppressed });
    }
    compare(old.inputs, feature.inputs, '', fields);
    if (fields.length > 0) {
      changes.push({ id: feature.id, kind: feature.kind, change: 'changed', moved: false, fields });
    }
  }
  for (const feature of was?.features ?? []) {
    if (!now.features.some((f) => f.id === feature.id)) {
      changes.push({ id: feature.id, kind: feature.kind, change: 'removed', moved: false, fields: [] });
    }
  }
  return changes;
}

function isGroup(value: InputValue | undefined): value is { [key: string]: InputValue } {
  return (
    typeof value === 'object' &&
    value !== null &&
    !Array.isArray(value) &&
    !(Object.keys(value).length === 1 && typeof value.expr === 'string')
  );
}

function compare(
  before: Record<string, InputValue>,
  after: Record<string, InputValue>,
  prefix: string,
  out: FieldChange[],
): void {
  const keys = [...Object.keys(after), ...Object.keys(before).filter((k) => !(k in after))];
  for (const key of keys) {
    if (key === 'id' && prefix === '') continue;
    const [a, b] = [before[key], after[key]];
    if (JSON.stringify(a) === JSON.stringify(b)) continue;
    if (isGroup(a) && isGroup(b)) {
      compare(a, b, `${prefix}${key}.`, out);
    } else {
      out.push({ field: `${prefix}${key}`, before: a ?? null, after: b ?? null });
    }
  }
}
