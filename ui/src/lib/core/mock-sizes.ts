// The sizes the view writes on the model beside what is picked, as the
// mocked core answers them (F-107, F-109), after
// crates/acw-tools/src/on_model.rs: a few of those the core knows, at the
// faces of the mock's boxes.
import { inputAt } from '../edit/fields';
import { resolve } from './mock-model';
import type { FeatureView, ModelSize, ParameterView, PartView, Selected, WorkedSize } from './types';

/** The feature that made a face, by the face's name: `base.end` and `holes[h1].wall`. */
const maker = (face: string) => face.split(/[.[]/, 1)[0]!;

/** The sizes of a sketch's shape that show, with the side of the box each acts at. */
const SHAPE_SIZES: [field: string, side: string, moves: number | null][] = [
  ['rect.length_mm', 'side[right]', 0.5],
  ['rect.width_mm', 'side[back]', 0.5],
  ['circle.d_mm', 'side[front]', null],
];

export function mockSizes(
  part: PartView,
  reference: NonNullable<Selected['reference']>,
  faces: string[],
  parameters: ParameterView[],
  worked: (feature: FeatureView) => WorkedSize[],
): ModelSize[] {
  const named = 'feature' in reference ? [reference.feature] : 'face' in reference ? [maker(reference.face)] : reference.edge.map(maker);
  const picked = part.features.filter((f) => named.includes(f.id)).at(-1);
  if (!picked || picked.suppressed) return [];
  const first = 'face' in reference ? reference.face : null;
  const at = (holds: (face: string) => boolean) => [...new Set(faces)].filter(holds).sort((a, b) => Number(b === first) - Number(a === first));
  const size = (feature: FeatureView, field: string, name: string, acts: string[], moves: number | null): ModelSize[] => {
    const value = resolve(inputAt(feature.inputs, field), parameters);
    return value === null ? [] : [{ feature: feature.id, name, value, unit: 'mm', faces: acts, field, moves }];
  };
  if (picked.kind === 'extrude') {
    const sketch = part.features.find((f) => f.id === picked.inputs.profile);
    const curve = (Array.isArray(sketch?.inputs.entities) ? (sketch.inputs.entities[0] as { id: string }) : null)?.id;
    const shape = (role: string) => at((face) => face === `${picked.id}.${role}`);
    return [
      ...size(picked, 'distance_mm', 'distance_mm', shape('end'), picked.inputs.operation === 'cut' ? -1 : 1),
      ...SHAPE_SIZES.flatMap(([field, side, moves]) =>
        sketch && curve !== undefined ? size(sketch, `entities[${curve}].${field}`, `${curve}.${field.split('.')[1]!}`, shape(side), moves) : [],
      ),
    ];
  }
  if (picked.kind === 'hole') {
    // The mock draws no plain hole, so its size stands at the face it goes into.
    const own = at((face) => face.startsWith(`${picked.id}[`));
    const acts = own.length > 0 ? own : at((face) => face === picked.inputs.face);
    return [
      ...size(picked, 'diameter_mm', 'diameter_mm', acts, null),
      ...worked(picked).map(({ name, value }): ModelSize => ({ feature: picked.id, name, value, unit: 'mm', faces: acts, field: null, moves: null })),
    ];
  }
  return [];
}
