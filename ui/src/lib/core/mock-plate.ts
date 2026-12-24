// How the mocked core's parts lie on the plates they are made for (F-506,
// F-801), after crates/acw-app/src/plate.rs. A part is one box here, so its
// box alone says where it goes: over the middle of the plate. The core also
// moves it aside for an exclusion zone; no part of the mock is that large.
import { shortestTurn } from './mock-assembly';
import { OVERHANG_MAX_DEG } from './mock-checks';
import { mockSide, type MockBox } from './mock-mesh';
import type { Laid } from './mock-orientation';
import type { OnPlate, PartMesh, PartView, PlateArea, Pose, PrinterProfile, Vec3 } from './types';

type Usable = PrinterProfile['usable'];

const UP: Vec3 = [0, 0, 1];

/** The direction of the part that points up, or `null` when it lay on a face it no longer has. */
function upOf(laid: Laid, box: MockBox): Vec3 | null {
  if (laid.face) {
    const [axis, side] = mockSide(box, laid.face) ?? [];
    if (axis === undefined || side === undefined) return null;
    return [0, 1, 2].map((i) => (i === axis ? -side : 0)) as Vec3;
  }
  if (!laid.up) return UP;
  const axis = 'XYZ'.indexOf(laid.up.slice(1));
  return [0, 1, 2].map((i) => (i === axis ? (laid.up!.startsWith('-') ? -1 : 1) : 0)) as Vec3;
}

function areaOf(usable: Usable): PlateArea {
  return {
    size_mm: [usable.x_mm, usable.y_mm],
    height_mm: usable.height_mm,
    edge_margin_mm: usable.edge_margin_mm,
    zones: usable.exclusion_zones.map(({ name, x_min_mm, y_min_mm, x_max_mm, y_max_mm }) => ({
      name,
      min_mm: [x_min_mm, y_min_mm],
      max_mm: [x_max_mm, y_max_mm],
    })),
  };
}

function poseOf(box: MockBox, laid: Laid, { size_mm: [x, y] }: PlateArea): Pose | null {
  const up = upOf(laid, box);
  if (!up) return null;
  const rotation = shortestTurn(up, UP);
  const middle = box.min.map((low, i) => (low + box.max[i]!) / 2);
  const reach = box.min.map((low, i) => (box.max[i]! - low) / 2);
  const turned = rotation.map((row) => row.reduce((sum, c, i) => sum + c * middle[i]!, 0));
  // Half the height of the turned box, which stands on the plate.
  const half = rotation[2].reduce((sum, c, i) => sum + Math.abs(c) * reach[i]!, 0);
  return { rotation, move_mm: [x / 2 - turned[0]!, y / 2 - turned[1]!, half - turned[2]!] };
}

/** Each part with a target that can be used, on its plate, in the model's order. */
export function mockPlates(
  parts: PartView[],
  meshes: PartMesh[],
  boxes: Map<string, MockBox>,
  laid: Record<string, Laid>,
  usableOf: (printer: string) => Usable | undefined,
): OnPlate[] {
  return parts.flatMap(({ id, made_for }) => {
    const usable = made_for?.target ? usableOf(made_for.target.printer.id) : undefined;
    if (!usable) return [];
    const plate = areaOf(usable);
    const box = meshes.some((m) => m.part === id && m.state === 'ready') ? boxes.get(id) : undefined;
    return [{ part: id, plate, pose: box ? poseOf(box, laid[id] ?? {}, plate) : null, overhang_max_deg: OVERHANG_MAX_DEG }];
  });
}
