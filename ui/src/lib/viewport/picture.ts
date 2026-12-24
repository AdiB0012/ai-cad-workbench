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
  SRGBColorSpace,
  Vector3,
  WebGLRenderTarget,
} from 'three';
import type { PartMesh, PlaceView } from '../core';
import { edgeLines, LIGHTER_SHARE, type ParsedMesh } from './mesh';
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
 * Where a camera that looks along `-direction` stands, so that all eight
 * corners of `box` are in the picture, in its middle, and the model fills it.
 * `fov` is the camera's vertical angle in degrees.
 */
export function pictureEye(box: Box3, direction: Vector3, fov: number, aspect: number): Vector3 {
  const right = new Vector3(0, 0, 1).cross(direction).normalize();
  const up = direction.clone().cross(right).normalize();
  const corners = [0, 1, 2, 3, 4, 5, 6, 7].map(
    (i) => new Vector3(i & 1 ? box.max.x : box.min.x, i & 2 ? box.max.y : box.min.y, i & 4 ? box.max.z : box.min.z),
  );
  const tall = Math.tan((fov * Math.PI) / 360) / MARGIN;
  // A corner is in the picture while it is no further to a side than the
  // camera is away from it, times the tangent of half the angle. So two
  // corners say how far away the camera must be, and what is between them.
  const reach = (axis: Vector3, tan: number) => {
    const most = Math.max(...corners.map((c) => c.dot(axis) + tan * c.dot(direction)));
    const least = Math.min(...corners.map((c) => c.dot(axis) - tan * c.dot(direction)));
    return { middle: (most + least) / 2, half: (most - least) / 2 };
  };
  const away = Math.max(reach(right, tall * aspect).half / (tall * aspect), reach(up, tall).half / tall);
  // The model does not fill the other way of the picture. Its middle there is
  // that of the smaller angle that it does fill from `away`, found in steps.
  const middle = (axis: Vector3, tan: number, steps = 10): number => {
    const { middle: at, half } = reach(axis, tan);
    return steps === 0 ? at : middle(axis, half / away, steps - 1);
  };
  return new Vector3()
    .addScaledVector(right, middle(right, tall * aspect))
    .addScaledVector(up, middle(up, tall))
    .addScaledVector(direction, away);
}

/** What the view has on the GPU of a mesh: its faces, its sharp edges and its smooth ones. */
export interface DrawnMesh {
  faces: BufferGeometry;
  sharp: BufferGeometry;
  smooth: BufferGeometry;
}

/**
 * A scene of `bodies` alone, lit as the viewport's, and the camera that looks
 * at them. A mesh that `drawn` has is taken from there: making a large one
 * again and handing it to the GPU would hold the page (NF-05). `dispose`
 * leaves those alone.
 */
export function pictureScene(
  bodies: SceneBody[],
  colors: PictureColors,
  drawn: ReadonlyMap<ParsedMesh, DrawnMesh> = new Map(),
): { scene: Scene; camera: PerspectiveCamera; dispose: () => void } {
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
  // Lighter whatever the view's setting is, so the same model gives the same picture.
  const lighter = new LineBasicMaterial({ color: colors.modelEdge, transparent: true, opacity: LIGHTER_SHARE });
  const geometries: BufferGeometry[] = [];
  const geometry = (position: Float32Array): BufferGeometry => {
    const made = new BufferGeometry().setAttribute('position', new BufferAttribute(position, 3));
    geometries.push(made);
    return made;
  };
  const make = (mesh: ParsedMesh): DrawnMesh => {
    const solid = geometry(mesh.positions);
    solid.setAttribute('normal', new BufferAttribute(mesh.normals, 3));
    solid.setIndex(new BufferAttribute(mesh.triangles, 1));
    return { faces: solid, sharp: geometry(edgeLines(mesh, false).points), smooth: geometry(edgeLines(mesh, true).points) };
  };
  const box = new Box3();
  for (const body of bodies) {
    const of = drawn.get(body.mesh) ?? make(body.mesh);
    const mesh = new Mesh(of.faces, body.standard ? standard : faces);
    const group = new Group();
    group.add(mesh, new LineSegments(of.sharp, lines), new LineSegments(of.smooth, lighter));
    stand(group, body.pose);
    scene.add(group);
    box.expandByObject(mesh);
  }

  const direction = directionOf('iso');
  const camera = new PerspectiveCamera(35, PICTURE_WIDTH / PICTURE_HEIGHT);
  camera.up.set(0, 0, 1);
  camera.position.copy(pictureEye(box, direction, camera.fov, camera.aspect));
  camera.lookAt(camera.position.clone().sub(direction));
  const distance = camera.position.distanceTo(box.getCenter(new Vector3()));
  const size = box.getSize(new Vector3()).length();
  camera.near = Math.max(distance - size, distance / 1000);
  camera.far = distance + size;
  camera.updateProjectionMatrix();
  const headlight = new DirectionalLight(0xffffff, 1.6);
  headlight.position.set(0.3, 0.5, 1);
  camera.add(headlight);
  scene.add(new HemisphereLight(0xffffff, 0x8a8a93, 2.2), camera);
  return {
    scene,
    camera,
    dispose: () => {
      for (const made of geometries) made.dispose();
      for (const material of [faces, standard, lines, lighter]) material.dispose();
    },
  };
}

/**
 * What the picture is drawn into, off the screen: the colours of a canvas,
 * with its smooth edges. Three.js writes a canvas's colours into a target
 * only when the target says it is a headset's. Then the shaders the view has
 * will do: to make others for the picture would hold the page (NF-05).
 */
export function pictureTarget(): WebGLRenderTarget {
  const target = new WebGLRenderTarget(PICTURE_WIDTH, PICTURE_HEIGHT, {
    samples: 4,
    colorSpace: SRGBColorSpace,
    // The bytes are those colours already: the GPU changes them no more.
    internalFormat: 'RGBA8',
  });
  return Object.assign(target, { isXRRenderTarget: true });
}

/**
 * The pixels of a picture as the GPU gives them, in the order an image has
 * them: the top row first, and each colour whole, not dimmed by how
 * see-through its pixel is.
 */
export function pictureImage(pixels: Uint8Array, width: number, height: number): Uint8ClampedArray<ArrayBuffer> {
  const image = new Uint8ClampedArray(pixels.length);
  for (let y = 0; y < height; y += 1) {
    const from = (height - 1 - y) * width * 4;
    const to = y * width * 4;
    for (let x = 0; x < width * 4; x += 4) {
      const alpha = pixels[from + x + 3]!;
      if (alpha === 0) continue;
      for (let c = 0; c < 3; c += 1) image[to + x + c] = (pixels[from + x + c]! * 255) / alpha;
      image[to + x + 3] = alpha;
    }
  }
  return image;
}
