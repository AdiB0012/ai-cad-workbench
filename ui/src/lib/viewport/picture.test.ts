import { readFileSync } from 'node:fs';
import { Box3, BoxGeometry, BufferGeometry, type LineBasicMaterial, LineSegments, Mesh, PerspectiveCamera, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import type { PartMesh, PlaceView, Pose } from '../core';
import { boxMesh } from '../core/mock-mesh';
import { edgeLines, parseMesh } from './mesh';
import { pictureEye, pictureImage, pictureKey, pictureScene, pictureStands } from './picture';
import { directionOf } from './views';

const at = (x: number): Pose => ({ rotation: [[1, 0, 0], [0, 1, 0], [0, 0, 1]], move_mm: [x, 0, 0] });
const mesh = (part: string, state: PartMesh['state'] = 'ready'): PartMesh => ({
  part,
  state,
  error: null,
  bodies: [{ body: 'main', standard_part: false, handle: part, triangles: 12, faces: [['top']], edges: [] }],
});
const place = (name: string, part: string, pose: Pose | null): PlaceView => ({
  place: name,
  part,
  input: {},
  pose,
  waits: false,
  error: null,
  intent: null,
});

/** The corners of `box` as `camera` shows them: from -1 to 1 in the picture. */
function corners(box: Box3, camera: PerspectiveCamera): Vector3[] {
  camera.updateMatrixWorld();
  return [0, 1, 2, 3, 4, 5, 6, 7].map((i) =>
    new Vector3(i & 1 ? box.max.x : box.min.x, i & 2 ? box.max.y : box.min.y, i & 4 ? box.max.z : box.min.z).project(camera),
  );
}

describe('the picture of a project (ACW-96)', () => {
  it('shows the parts where they stand once they do, and waits for a rebuild', () => {
    const meshes = [mesh('wheel'), mesh('nose')];
    const keys = (places: PlaceView[]) => pictureStands(meshes, places)?.map((s) => s.key);
    expect(keys([])).toEqual(['wheel', 'nose']);
    expect(keys([place('w', 'wheel', null)])).toEqual(['wheel', 'nose']);
    expect(keys([place('l', 'wheel', at(1)), place('r', 'wheel', at(2))])).toEqual(['l|wheel', 'r|wheel', 'nose']);
    expect(pictureStands([mesh('wheel'), mesh('nose', 'building')], [])).toBeNull();
    // A part that failed has no bodies; the others still make a picture.
    expect(pictureStands([mesh('wheel'), { ...mesh('nose', 'failed'), bodies: [] }], [])).toHaveLength(1);
  });

  it('is another one for another model, place or project alone', () => {
    const one = pictureStands([mesh('wheel')], [place('l', 'wheel', at(1))])!;
    const moved = pictureStands([mesh('wheel')], [place('l', 'wheel', at(2))])!;
    const renamed = pictureStands([mesh('wheel')], [place('front', 'wheel', at(1))])!;
    expect(pictureKey('/a', one)).toBe(pictureKey('/a', renamed));
    expect(pictureKey('/a', one)).not.toBe(pictureKey('/a', moved));
    expect(pictureKey('/a', one)).not.toBe(pictureKey('/b', one));
  });

  it('holds all of a flat, a tall, a long and a tiny model, in its middle, and is filled by it', () => {
    for (const size of [[200, 150, 3], [10, 10, 250], [400, 8, 8], [1, 1, 1]] as const) {
      const box = new Box3(new Vector3(20, -30, 5), new Vector3(20 + size[0], -30 + size[1], 5 + size[2]));
      const camera = new PerspectiveCamera(35, 16 / 9, 0.1, 5000);
      const direction = directionOf('iso');
      camera.up.set(0, 0, 1);
      camera.position.copy(pictureEye(box, direction, 35, 16 / 9));
      camera.lookAt(camera.position.clone().sub(direction));
      const seen = corners(box, camera);
      const reach = (['x', 'y'] as const).map((axis) => {
        const values = seen.map((c) => c[axis]);
        return { least: Math.min(...values), most: Math.max(...values) };
      });
      // The side that decides fills the picture up to the margin, evenly.
      const full = reach.reduce((a, b) => (b.most > a.most ? b : a));
      expect(full.most, size.join('x')).toBeCloseTo(1 / 1.12, 5);
      expect(full.least, size.join('x')).toBeCloseTo(-1 / 1.12, 5);
      for (const { least, most } of reach) {
        expect(most, size.join('x')).toBeLessThan(0.9);
        expect(least + most, size.join('x')).toBeCloseTo(0, 3);
      }
    }
  });

  it('puts every body at its place in front of the camera', () => {
    const parsed = parseMesh(boxMesh([0, 0, 0], [10, 10, 10]));
    const body = { mesh: parsed, waiting: false, standard: false };
    const { scene, camera, dispose } = pictureScene(
      [{ ...body, key: 'a', pose: at(0) }, { ...body, key: 'b', pose: at(90), standard: true }],
      { model: '#fff', standardPart: '#888', modelEdge: '#000' },
    );
    const box = new Box3().setFromObject(scene);
    expect([box.min.x, box.max.x]).toEqual([0, 100]);
    for (const corner of corners(box, camera)) {
      expect(Math.max(Math.abs(corner.x), Math.abs(corner.y), Math.abs(corner.z))).toBeLessThan(1);
    }
    dispose();
  });

  it('draws the lines between smooth faces lighter than sharp edges (F-109)', () => {
    // A plate with a rounded edge around its top, as the worker made it.
    const bytes = readFileSync(new URL('./fixtures/rounded-plate.bin', import.meta.url));
    const mesh = parseMesh(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength));
    const { scene, dispose } = pictureScene(
      [{ key: 'a', pose: null, waiting: false, standard: false, mesh }],
      { model: '#fff', standardPart: '#888', modelEdge: '#000' },
    );
    const lines: LineSegments[] = [];
    scene.traverse((object) => object instanceof LineSegments && lines.push(object));
    expect(lines.map((l) => (l.material as LineBasicMaterial).opacity)).toEqual([1, 0.3]);
    expect(lines.map((l) => l.geometry.getAttribute('position').array)).toEqual([edgeLines(mesh, false).points, edgeLines(mesh, true).points]);
    dispose();
  });

  it('takes what the view has drawn, and leaves it to the view (NF-05)', () => {
    const colors = { model: '#fff', standardPart: '#888', modelEdge: '#000' };
    const [inView, elsewhere] = [parseMesh(boxMesh([0, 0, 0], [10, 10, 10])), parseMesh(boxMesh([0, 0, 0], [5, 5, 5]))];
    const body = (key: string, mesh: typeof inView) => ({ key, mesh, pose: null, waiting: false, standard: false });
    const lines = () => ({ geometry: new BufferGeometry(), segmentEdge: new Uint32Array(), reach: 0 });
    const of = { faces: new BoxGeometry(10, 10, 10), sharp: lines(), smooth: lines() };
    const freed: unknown[] = [];
    for (const geometry of [of.faces, of.sharp.geometry, of.smooth.geometry]) geometry.addEventListener('dispose', () => freed.push(geometry));

    const { scene, dispose } = pictureScene([body('a', inView), body('b', elsewhere)], colors, new Map([[inView, of]]));
    const used: BufferGeometry[] = [];
    scene.traverse((object) => (object instanceof Mesh || object instanceof LineSegments) && used.push(object.geometry));
    expect(used.slice(0, 3)).toEqual([of.faces, of.sharp.geometry, of.smooth.geometry]);
    expect(used).toHaveLength(6);
    const own = used.slice(3);
    for (const geometry of own) geometry.addEventListener('dispose', () => freed.push(geometry));
    dispose();
    expect(freed).toEqual(own);
  });

  it('turns the rows of the graphics card round, and makes see-through colours whole', () => {
    // Two pixels wide, three rows from the bottom up; colours come dimmed by how see-through they are.
    const clear = [0, 0, 0, 0];
    const pixels = Uint8Array.from([[10, 20, 30, 255], clear, clear, [64, 32, 0, 128], [1, 1, 1, 1], [200, 100, 50, 255]].flat());
    expect([...pictureImage(pixels, 2, 3)]).toEqual(
      [[255, 255, 255, 1], [200, 100, 50, 255], clear, [128, 64, 0, 128], [10, 20, 30, 255], clear].flat(),
    );
  });
});
