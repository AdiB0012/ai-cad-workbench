// Puts a drawn part where the core says it stands (F-111, F-117).
import { Matrix4, type Object3D, type Vector3 } from 'three';
import type { Pose } from '../core';

/** A pose as a matrix; `null` is the part as modeled. */
export function matrixOf(pose: Pose | null): Matrix4 {
  const matrix = new Matrix4();
  if (pose) {
    const [[a, b, c], [d, e, f], [g, h, i]] = pose.rotation;
    const [x, y, z] = pose.move_mm;
    matrix.set(a, b, c, x, d, e, f, y, g, h, i, z, 0, 0, 0, 1);
  }
  return matrix;
}

/** Stands `object` at `pose`, with everything in it, or `by` away from there. */
export function stand(object: Object3D, pose: Pose | null, by?: Vector3): void {
  object.matrixAutoUpdate = false;
  object.matrix.copy(matrixOf(pose));
  if (by) object.matrix.premultiply(new Matrix4().makeTranslation(by));
  object.updateMatrixWorld(true);
}
