// The analysis slice of the mocked core (F-600), after
// crates/acw-app/src/analysis.rs: each part's size and mass, and what the
// parts are together. A part counts once for each place it stands at, and
// once while it has none. The centre of mass is that of the parts at their
// places, or of all of them as modeled while no part has one.
import { isReference } from '../references';
import type { MockBox } from './mock-mesh';
import type { Analysed, Analysis, MissingMass, PartMesh, PartView, PlaceView, Vec3 } from './types';

export function noAnalysis(): Analysis {
  return { parts: [], mass_g: null, mass_accuracy_pct: null, pieces: 0, centre_of_mass_mm: null, centre_mass_g: null, placed: false, adrift: [] };
}

/** The analysis of `parts`, weighed already, whose bodies `boxes` holds. `volume` gives a part's volume in mm³. */
export function mockAnalysis(
  parts: PartView[],
  meshes: PartMesh[],
  boxes: Map<string, MockBox>,
  places: PlaceView[],
  volume: (part: PartView) => number,
): Analysis {
  const analysis: Analysis = { ...noAnalysis(), placed: places.length > 0 };
  const lumps: { mass: number; at: Vec3 }[] = [];
  let total = 0;
  for (const part of parts.filter((one) => !isReference(one))) {
    const mesh = meshes.find((m) => m.part === part.id);
    const box = mesh?.state === 'ready' ? boxes.get(part.id) : undefined;
    const own = places.filter((p) => p.part === part.id);
    const count = Math.max(own.length, 1);
    const weight = box ? part.weight : null;
    if (weight) {
      analysis.pieces += count;
      analysis.mass_accuracy_pct = Math.max(analysis.mass_accuracy_pct ?? 0, weight.accuracy_pct);
      total += count * weight.mass_g;
      const at = weight.centre_of_mass_mm;
      if (!analysis.placed) lumps.push({ mass: weight.mass_g, at });
      for (const { pose } of own) {
        if (pose) lumps.push({ mass: weight.mass_g, at: pose.move_mm.map((m, i) => m + pose.rotation[i]!.reduce((sum, c, k) => sum + c * at[k]!, 0)) as Vec3 });
      }
      if (analysis.placed && (own.length === 0 || own.some((p) => p.pose === null))) analysis.adrift.push(part.id);
    }
    const analysed: Analysed = {
      part: part.id,
      count,
      size_mm: box ? (box.min.map((low, i) => box.max[i]! - low) as Vec3) : null,
      min_mm: box ? ([...box.min] as Vec3) : null,
      volume_mm3: box ? volume(part) : null,
      mass_g: weight ? count * weight.mass_g : null,
      missing: weight ? null : missingOf(part, mesh, box !== undefined),
    };
    analysis.parts.push(analysed);
  }
  if (total > 0) analysis.mass_g = total;
  const standing = lumps.reduce((sum, { mass }) => sum + mass, 0);
  if (standing > 0) {
    analysis.centre_mass_g = standing;
    analysis.centre_of_mass_mm = [0, 1, 2].map((i) => lumps.reduce((sum, { mass, at }) => sum + mass * at[i]!, 0) / standing) as Vec3;
  }
  return analysis;
}

function missingOf(part: PartView, mesh: PartMesh | undefined, built: boolean): MissingMass {
  if (!mesh || mesh.state === 'building') return 'waits';
  if (mesh.state === 'failed') return 'not_built';
  if (!built) return 'empty';
  return part.made_for?.target ? 'refused' : 'no_target';
}
