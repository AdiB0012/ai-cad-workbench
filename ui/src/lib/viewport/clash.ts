// What two parts share, what lies in the room a component keeps free (F-404),
// the air between two parts where it is too thin, or how far a tool gets
// (F-112): the one finding the view shows. Its two things are
// drawn see-through and all else faint (see the scene); here is what lies over
// them: the shared solid, or the line across the gap, and a ring that keeps
// its size on the screen, so a spot of a tenth of a millimetre is found on a
// whole car. It takes no click, and it lives apart from the scene so that it
// can be tested without WebGL.
import {
  BufferAttribute,
  BufferGeometry,
  CanvasTexture,
  DoubleSide,
  Group,
  LineBasicMaterial,
  LineSegments,
  Mesh,
  MeshStandardMaterial,
  type Plane,
  Sprite,
  SpriteMaterial,
  SRGBColorSpace,
  Vector3,
} from 'three';
import type { Pose, Vec3 } from '../core';
import { clearDrawn, pixelAt } from './label';
import { edgeLines, type ParsedMesh } from './mesh';
import { stand } from './pose';
import type { FaceAt } from './scene';

/** A finding as the scene draws it. Every point is where the parts stand. */
export interface ClashDrawing {
  /** `close` also for what cannot be put in and what lies in a keep-out zone: all are warnings. */
  kind: 'overlap' | 'close';
  /** The bodies of its two things, by key. */
  things: [ReadonlySet<string>, ReadonlySet<string>];
  /** The first thing is drawn solid: it is small and shares no room with the other, which stands in its way. */
  solid?: boolean;
  /** What the two share, or `null` for a gap and while its mesh is not there. */
  shape: { mesh: ParsedMesh; pose: Pose } | null;
  /** The shortest way across a gap, or the way of a tool to what stops it. */
  gap: [Vec3, Vec3] | null;
  /** The faces a gap lies between: they show in its colour. */
  faces: FaceAt[];
  /** Where the ring stands, or `null` without one, and how far what it marks reaches from there, in mm. */
  at: Vec3 | null;
  reach: number;
}

/** After the bodies, which are see-through, and after the skeleton. */
const ORDER = 6;

/** The ring's size on the screen, in CSS pixels, how thick it is, and how sharp it is drawn. */
const RING_PX = 44;
const RING_LINE_PX = 2.5;
const RING_SCALE = 3;

export class ClashLayer {
  /** What the scene draws. */
  readonly group = new Group();
  private drawing: ClashDrawing | null = null;
  private colors = { overlap: '#DC2626', close: '#D97706', behind: '#FFFFFF' };
  private planes: Plane[] | null = null;
  /** One CSS pixel at a distance of 1 mm from the camera. */
  private pixel = 1 / 1000;

  constructor() {
    this.group.name = 'clash';
  }

  /** Draws `drawing` and nothing else; `null` takes it away. */
  set(drawing: ClashDrawing | null): void {
    this.drawing = drawing;
    this.draw();
  }

  /** What it draws, or `null`. */
  get shown(): ClashDrawing | null {
    return this.drawing;
  }

  /** `behind` is the colour around the ring, so it reads over a part. */
  setColors(overlap: string, close: string, behind: string): void {
    this.colors = { overlap, close, behind };
    this.draw();
  }

  /** Keeps the ring at its size on a screen `height` CSS pixels high, seen at `fov` degrees. */
  setScreen(height: number, fov: number): void {
    this.pixel = pixelAt(height, fov);
    this.draw();
  }

  /** Cuts what two parts share as the parts are cut. */
  setClipping(planes: Plane[] | null): void {
    this.planes = planes;
    this.draw();
  }

  dispose(): void {
    this.set(null);
  }

  private draw(): void {
    clearDrawn(this.group);
    if (!this.drawing) return;
    const { kind, shape, gap, at } = this.drawing;
    const color = this.colors[kind];
    if (shape) this.group.add(solid(shape.mesh, shape.pose, color, this.planes));
    if (gap) {
      const line = new BufferGeometry().setFromPoints(gap.map((point) => new Vector3(...point)));
      this.group.add(new LineSegments(line, new LineBasicMaterial({ color, transparent: true, depthTest: false })));
    }
    const ring = at && ringSprite(color, this.colors.behind, this.pixel);
    if (at && ring) {
      ring.position.set(...at);
      this.group.add(ring);
    }
    this.group.traverse((object) => {
      object.renderOrder = object instanceof Sprite ? ORDER + 1 : ORDER;
    });
  }
}

/** What two parts share, solid in `color` with its edges. The parts write no depth, so it shows through them. */
function solid(parsed: ParsedMesh, pose: Pose, color: string, clippingPlanes: Plane[] | null): Group {
  const faces = new BufferGeometry();
  faces.setAttribute('position', new BufferAttribute(parsed.positions, 3));
  faces.setAttribute('normal', new BufferAttribute(parsed.normals, 3));
  faces.setIndex(new BufferAttribute(parsed.triangles, 1));
  const edges = new BufferGeometry();
  edges.setAttribute('position', new BufferAttribute(edgeLines(parsed, false).points, 3));
  // Transparent only to be drawn after the parts, so none of them lies over it.
  const late = { color, transparent: true, clippingPlanes };
  const group = new Group();
  group.add(
    new Mesh(faces, new MeshStandardMaterial({ ...late, roughness: 0.6, metalness: 0.05, side: DoubleSide, polygonOffset: true, polygonOffsetFactor: 1, polygonOffsetUnits: 1 })),
    new LineSegments(edges, new LineBasicMaterial(late)),
  );
  stand(group, pose);
  return group;
}

/** A ring in `color` between two lines of `behind`, or `null` where nothing can draw it. */
function ringSprite(color: string, behind: string, pixel: number): Sprite | null {
  if (typeof document === 'undefined') return null;
  const canvas = document.createElement('canvas');
  const context = canvas.getContext('2d');
  if (!context) return null;
  canvas.width = canvas.height = RING_PX * RING_SCALE;
  const middle = canvas.width / 2;
  for (const [style, width] of [
    [behind, 2 * RING_LINE_PX],
    [color, RING_LINE_PX],
  ] as const) {
    context.strokeStyle = style;
    context.lineWidth = width * RING_SCALE;
    context.beginPath();
    context.arc(middle, middle, middle - RING_LINE_PX * RING_SCALE, 0, 2 * Math.PI);
    context.stroke();
  }
  const map = new CanvasTexture(canvas);
  map.colorSpace = SRGBColorSpace;
  const sprite = new Sprite(new SpriteMaterial({ map, depthTest: false, depthWrite: false, sizeAttenuation: false }));
  sprite.scale.set(RING_PX * pixel, RING_PX * pixel, 1);
  return sprite;
}
