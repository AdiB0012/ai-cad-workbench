// The preview slice as the mocked core makes it (F-205), after
// crates/acw-app/src/preview.rs: the staged model compared with the
// committed one. The mock keeps no part field but how the part lies, has no
// tool that sets an alias or moves a feature, and its lofts never swing out,
// so its preview has no such rows; src/lib/preview.test.ts covers their
// wording.
// Its skeleton and places come from ./mock-assembly, its plates from
// ./mock-plate, its checks from ./mock-checks.
import { fieldText } from '../edit/fields';
import { mockWeight } from './mock-mass';
import type { MockBox } from './mock-mesh';
import { evaluated, resolve, volume } from './mock-model';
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
  SizeChange,
} from './types';

/** The parts and parameters, as the mocked core keeps a model. */
interface Model {
  parts: PartView[];
  parameters: ParameterView[];
  /** The parts with the points of the interfaces they take, where they take any (F-118). */
  seated?: PartView[];
  /** The project's default target (F-800). */
  made_for: MadeFor | null;
  /** How each part was laid on the plate (F-506). */
  laid?: Record<string, Laid>;
}

/** The cuts of a part and what it is a piece of, by the names `acw-app/src/preview.rs` gives them. */
function cutsAndPiece(part: PartView | undefined): Record<string, InputValue> {
  const cuts = part?.cuts?.map(({ id, across, at_mm }) => [`split.${id}`, `${across} ${fieldText(at_mm)}`] as const) ?? [];
  const { piece } = part ?? {};
  return { ...Object.fromEntries(cuts), ...(piece && { 'piece.of': piece.of }), ...(piece?.number !== undefined && { 'piece.number': piece.number }) };
}

/** Each field that is another one in `after`. */
function compareFields(before: Record<string, InputValue>, after: Record<string, InputValue>): FieldChange[] {
  const fields = [...new Set([...Object.keys(before), ...Object.keys(after)])];
  return fields.filter((field) => before[field] !== after[field]).map((field) => ({ field, before: before[field] ?? null, after: after[field] ?? null }));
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
): Omit<PreviewView, 'blueprints' | 'traces' | 'skeleton' | 'interfaces' | 'places' | 'joints' | 'rules' | 'plates' | 'slicing' | 'checks' | 'balance'> {
  const handles = (mesh: PartMesh | undefined) => JSON.stringify(mesh?.bodies.map((b) => b.handle) ?? null);
  const partOf = (model: Model, id: string) => (model.seated ?? model.parts).find((p) => p.id === id);
  const altered = (id: string) => {
    const now = partOf(staged, id);
    const was = partOf(committed, id);
    // A name alone rebuilds nothing.
    return now !== undefined && featureChanges(was, now).some((c) => c.change !== 'changed' || c.fields.some((f) => f.field !== 'name'));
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
    // What a mirrored part has is its original's, whose own entry says how it changes (F-101).
    const features = now && !now.follows ? featureChanges(was, now) : [];
    const link: FieldChange[] = was?.follows === now?.follows ? [] : [{ field: 'mirrored.of', before: was?.follows ?? null, after: now?.follows ?? null }];
    // Where a part is cut, and whose piece one is (F-803).
    const own = compareFields(cutsAndPiece(was), cutsAndPiece(now));
    const before = was ? measured(boxes.get(part.id), was, committed.parameters, materials) : null;
    const after = now ? measured(stagedBoxes.get(part.id), now, staged.parameters, materials) : null;
    // A new target, such as another material, changes the mass alone (F-600).
    const reweighed = JSON.stringify(before?.weight ?? null) !== JSON.stringify(after?.weight ?? null);
    const [stood, lies] = [liesOn(committed, part.id), liesOn(staged, part.id)];
    const fields: FieldChange[] = [
      ...(was && now && was.name !== now.name ? [{ field: 'name', before: was.name, after: now.name }] : []),
      ...(stood === lies ? [] : [{ field: 'orientation.lies', before: stood, after: lies }]),
      ...(now ? [...link, ...own] : []),
    ];
    if (!rebuilt.has(part.id) && features.length === 0 && fields.length === 0 && !reweighed && was && now) continue;
    parts.push({
      part: part.id,
      name: part.name,
      change: !was ? 'added' : !now ? 'removed' : 'changed',
      fields: was && now ? fields : now ? [...link, ...own] : [],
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
    sizes: meshes.flatMap((mesh) => sizeChanges(mesh, committed, staged)),
    meshes,
  };
}

/** The face the part lies on, or the direction that points up, as the core's `orientation.lies` says it. */
function liesOn(model: Model, id: string): string {
  const { face, up } = mockLies(model.laid?.[id]);
  return face ?? up ?? '';
}

/** The faces a size of the mocked features acts at: a box has an end and flat marks for its holes. */
const ACTS_AT: Record<string, (feature: string) => (face: string) => boolean> = {
  distance_mm: (feature) => (face) => face === `${feature}.end`,
  diameter_mm: (feature) => (face) => face.startsWith(`${feature}[`),
};

/** The lengths of a part's features that change, and where they act: a few of those the core knows. */
function sizeChanges(mesh: PartMesh, committed: Model, staged: Model): SizeChange[] {
  const features = (model: Model) => model.parts.find((p) => p.id === mesh.part)?.features ?? [];
  const names = [...new Set(mesh.bodies.flatMap((body) => body.faces.flat()))];
  return features(staged).flatMap((feature) => {
    const old = features(committed).find((f) => f.id === feature.id && f.kind === feature.kind);
    if (!old || old.suppressed || feature.suppressed) return [];
    return Object.entries(ACTS_AT).flatMap(([size, at]): SizeChange[] => {
      const [was, now] = [resolve(old.inputs[size], committed.parameters), resolve(feature.inputs[size], staged.parameters)];
      if (was === null || now === null || Math.abs(now - was) < 0.005) return [];
      return [{ part: mesh.part, feature: feature.id, size, change: now - was, unit: 'mm', faces: names.filter(at(feature.id)) }];
    });
  });
}

function measured(box: MockBox | undefined, part: PartView, parameters: ParameterView[], materials: MaterialsView): Measured | null {
  if (!box) return null;
  const solid = volume(part, parameters);
  return {
    size_mm: [box.max[0] - box.min[0], box.max[1] - box.min[1], box.max[2] - box.min[2]],
    min_mm: [...box.min],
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
      changes.push({ id: feature.id, name: feature.name, kind: feature.kind, change: 'added', moved: false, fields: [] });
      continue;
    }
    const fields: FieldChange[] = [];
    if (old.name !== feature.name) fields.push({ field: 'name', before: old.name, after: feature.name });
    if (old.suppressed !== feature.suppressed) {
      fields.push({ field: 'suppressed', before: old.suppressed, after: feature.suppressed });
    }
    compare(old.inputs, feature.inputs, '', fields);
    if (fields.length > 0) {
      changes.push({ id: feature.id, name: feature.name, kind: feature.kind, change: 'changed', moved: false, fields });
    }
  }
  for (const feature of was?.features ?? []) {
    if (!now.features.some((f) => f.id === feature.id)) {
      changes.push({ id: feature.id, name: feature.name, kind: feature.kind, change: 'removed', moved: false, fields: [] });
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
