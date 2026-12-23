// The standard views of the viewport (F-109, docs/architecture.md,
// "Viewport"): where the camera looks from, and which of them it shows now.
// Each looks along an axis of the model, in the CAD convention: Z points
// up, and the front looks along +Y, as the names of a sketch's sides do.
import { PerspectiveCamera, type Quaternion, Vector3 } from 'three';

export const STANDARD_VIEWS = ['iso', 'front', 'back', 'left', 'right', 'top', 'bottom'] as const;
export type StandardView = (typeof STANDARD_VIEWS)[number];

/** The key of each view, numbered as FreeCAD numbers them. */
export const VIEW_KEYS: Record<StandardView, string> = {
  iso: '0',
  front: '1',
  top: '2',
  right: '3',
  back: '4',
  bottom: '5',
  left: '6',
};

/**
 * How far the camera leans off the Z axis to look from above or below, as
 * a share of its distance. Straight along Z, no way is up: this much makes
 * X point right in both, and shows nowhere.
 */
const LEAN = 1e-5;

/** From what the camera looks at to the camera. */
const DIRECTIONS: Record<StandardView, Vector3> = {
  iso: new Vector3(260, -260, 200),
  front: new Vector3(0, -1, 0),
  back: new Vector3(0, 1, 0),
  left: new Vector3(-1, 0, 0),
  right: new Vector3(1, 0, 0),
  top: new Vector3(0, -LEAN, 1),
  bottom: new Vector3(0, -LEAN, -1),
};

/** Where `view` looks from: the way from what it looks at to the camera, of length 1. */
export function directionOf(view: StandardView): Vector3 {
  return DIRECTIONS[view].clone().normalize();
}

/** How a camera at `direction` from what it looks at is turned, with Z up. */
export function turnedTo(direction: Vector3): Quaternion {
  const camera = new PerspectiveCamera();
  camera.up.set(0, 0, 1);
  camera.position.copy(direction);
  camera.lookAt(0, 0, 0);
  return camera.quaternion;
}

const TURNED = STANDARD_VIEWS.map((view) => [view, turnedTo(directionOf(view))] as const);

/** How far the camera turns past level with a face it has to turn to: the sine of 30 degrees. */
const TURN_TO = 0.5;

/**
 * From where to look at triangles that face along `normals`, each as long
 * as its triangle is large. That is `direction`, from where the camera
 * looks now, when it shows one of them. An underside shows from nowhere
 * above: then the camera goes to the other side of the surface, as far
 * from its plane as before.
 */
export function showing(direction: Vector3, normals: Vector3[]): Vector3 {
  if (normals.some((normal) => normal.dot(direction) > 0)) {
    return direction;
  }
  const facing = normals.reduce((sum, normal) => sum.add(normal), new Vector3()).normalize();
  const ahead = facing.dot(direction);
  return direction.clone().addScaledVector(facing, Math.max(-ahead, TURN_TO) - ahead).normalize();
}

/** How far a turn may be off a view and still count as it: far less than one pixel of a drag turns. */
const SAME = 1e-9;

/** The view a camera turned by `turn` shows, or `null` once the user has turned it another way. */
export function viewOf(turn: Quaternion): StandardView | null {
  return TURNED.find(([, view]) => 1 - Math.abs(view.dot(turn)) < SAME)?.[0] ?? null;
}
