// The small picture of a project's model for the list of recent projects
// (ACW-96): the parts alone, from the standard corner, filling the picture,
// on a see-through ground, so it fits the light and the dark theme.
import {
  Box3,
  BufferAttribute,
  BufferGeometry,
  DirectionalLight,
  Group,
  HemisphereLight,
  LineBasicMaterial,
  LineSegments,
  Mesh,
  MeshStandardMaterial,
  PerspectiveCamera,
  Scene,
  Vector3,
} from 'three';
import type { PartMesh, PlaceView } from '../core';
import { edgeSegments } from './mesh';
import { stand } from './pose';
import type { SceneBody } from './scene';
import { standsOf, type Stand } from './stands';
import { directionOf } from './views';

/** The picture's size: sharp on the start page's cards, also on a high-DPI screen. */
export const PICTURE_WIDTH = 560;
export const PICTURE_HEIGHT = 315;

/** The picture leaves this share of its size around the model. */
const MARGIN = 1.12;

/** What a picture takes of the theme's colours. */
export interface PictureColors {
  model: string;
  standardPart: string;
  modelEdge: string;
}

/**
 * The bodies the picture shows: where the parts stand once any does (F-111),
 * else as modeled. `null` while a part still waits for its rebuild: its
 * picture would be out of date at once.
 */
export function pictureStands(meshes: PartMesh[], places: PlaceView[]): Stand[] | null {
  if (meshes.some((m) => m.state === 'building')) return null;
  return standsOf(places.some((p) => p.pose) ? 'assemble' : 'design', meshes, places);
}

/** Names what a picture of `stands` shows, so the same model is drawn once. */
export function pictureKey(folder: string, stands: Stand[]): string {
  return JSON.stringify([folder, stands.map(({ handle, pose }) => [handle, pose])]);
}

/**
 * How far a camera that looks along `-direction` at the middle of `box`
 * stays from it, so that all eight corners are in the picture and the model
 * fills it. `fov` is the camera's vertical angle in degrees.
 */
export function pictureDistance(box: Box3, direction: Vector3, fov: number, aspect: number): number {
  const middle = box.getCenter(new Vector3());
  const right = new Vector3(0, 0, 1).cross(direction).normalize();
  const up = direction.clone().cross(right).normalize();
  const tall = Math.tan((fov * Math.PI) / 360);
  let distance = 1;
  for (let i = 0; i < 8; i += 1) {
    const corner = new Vector3(
      i & 1 ? box.max.x : box.min.x,
      i & 2 ? box.max.y : box.min.y,
      i & 4 ? box.max.z : box.min.z,
    ).sub(middle);
    const reach = Math.max(Math.abs(corner.dot(right)) / (tall * aspect), Math.abs(corner.dot(up)) / tall);
    distance = Math.max(distance, corner.dot(direction) + reach * MARGIN);
  }
  return distance;
}

/** A scene of `bodies` alone, lit as the viewport's, and the camera that looks at them. */
export function pictureScene(bodies: SceneBody[], colors: PictureColors): { scene: Scene; camera: PerspectiveCamera; dispose: () => void } {
  const scene = new Scene();
  const faces = new MeshStandardMaterial({
    color: colors.model,
    roughness: 0.6,
    metalness: 0.05,
    polygonOffset: true,
    polygonOffsetFactor: 1,
    polygonOffsetUnits: 1,
  });
  const standard = faces.clone();
  standard.color.set(colors.standardPart);
  const lines = new LineBasicMaterial({ color: colors.modelEdge });
  const geometries: BufferGeometry[] = [];
  const geometry = (position: Float32Array): BufferGeometry => {
    const made = new BufferGeometry().setAttribute('position', new BufferAttribute(position, 3));
    geometries.push(made);
    return made;
  };
  const box = new Box3();
  for (const body of bodies) {
    const solid = geometry(body.mesh.positions);
    solid.setAttribute('normal', new BufferAttribute(body.mesh.normals, 3));
    solid.setIndex(new BufferAttribute(body.mesh.triangles, 1));
    const mesh = new Mesh(solid, body.standard ? standard : faces);
    const group = new Group();
    group.add(mesh, new LineSegments(geometry(edgeSegments(body.mesh)), lines));
    stand(group, body.pose);
    scene.add(group);
    box.expandByObject(mesh);
  }

  const direction = directionOf('iso');
  const camera = new PerspectiveCamera(35, PICTURE_WIDTH / PICTURE_HEIGHT);
  const distance = pictureDistance(box, direction, camera.fov, camera.aspect);
  const size = box.getSize(new Vector3()).length();
  camera.near = Math.max(distance - size, distance / 1000);
  camera.far = distance + size;
  camera.updateProjectionMatrix();
  const middle = box.getCenter(new Vector3());
  camera.up.set(0, 0, 1);
  camera.position.copy(middle).addScaledVector(direction, distance);
  camera.lookAt(middle);
  const headlight = new DirectionalLight(0xffffff, 1.6);
  headlight.position.set(0.3, 0.5, 1);
  camera.add(headlight);
  scene.add(new HemisphereLight(0xffffff, 0x8a8a93, 2.2), camera);
  return {
    scene,
    camera,
    dispose: () => {
      for (const made of geometries) made.dispose();
      for (const material of [faces, standard, lines]) material.dispose();
    },
  };
}
