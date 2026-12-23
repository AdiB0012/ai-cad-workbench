// The project's skeleton in the viewport (F-117, docs/architecture.md,
// "Viewport"): each axis as a dashed line, each plane as a faint sheet with
// a dashed outline, each point as a small cross, all with their names. The
// core says where an element is; how far it is drawn follows the parts in
// view, since an axis and a plane have no end. It lies over the model and
// cannot be picked. It lives apart from the scene so that it can be tested
// without WebGL.
import {
  Box3,
  BufferAttribute,
  BufferGeometry,
  CanvasTexture,
  DoubleSide,
  Group,
  LineBasicMaterial,
  LineDashedMaterial,
  LineSegments,
  type Material,
  Mesh,
  MeshBasicMaterial,
  Sprite,
  SRGBColorSpace,
  SpriteMaterial,
  Vector3,
} from 'three';
import type { Frame } from '../core';

/** One element as the layer draws it. */
export interface SkeletonMark {
  frame: Frame;
  /** The name beside it, or `null` for none, as where an element was before a change. */
  label: string | null;
  /** In the accent colour: picked, or where a waiting change puts it. */
  accent: boolean;
}

/** An axis and a plane reach past the parts by this share of their size. */
const REACH = 0.12;
/** The least size the skeleton is drawn for, in mm: a project without parts has none. */
const MIN_SIZE_MM = 100;
/** The arms of a point's cross and the dashes, as shares of the size drawn for. */
const CROSS = 1 / 40;
const DASH = 1 / 60;

/** A name's height on the screen, in CSS pixels, and how sharp it is drawn. */
const LABEL_PX = 12;
const LABEL_SCALE = 3;

/** Drawn after the model and its ghost, the names last. */
const ORDER = 3;

export class SkeletonLayer {
  /** What the scene draws: one group per element. */
  readonly group = new Group();
  private marks: SkeletonMark[] = [];
  private around = new Box3();
  private colors = { plain: '#62626B', accent: '#2563EB', behind: '#FFFFFF' };
  /** One CSS pixel at a distance of 1 mm from the camera. */
  private pixel = 1 / 1000;

  constructor() {
    this.group.name = 'skeleton';
  }

  /** Draws `marks` and nothing else, as far as the parts in `parts` reach. */
  set(marks: SkeletonMark[], parts: Box3): void {
    this.marks = marks;
    this.around = parts.clone();
    for (const { frame } of marks) this.around.expandByPoint(new Vector3(...frame.point));
    this.draw();
  }

  /** How many elements it draws. */
  get size(): number {
    return this.group.children.length;
  }

  /** What the elements stand around, to look at while no part shows. */
  get box(): Box3 {
    return this.marks.length === 0 ? new Box3() : atLeast(this.around, MIN_SIZE_MM);
  }

  /** `behind` is the colour of the plate a name stands on, so it reads over a part. */
  setColors(plain: string, accent: string, behind: string): void {
    this.colors = { plain, accent, behind };
    this.draw();
  }

  /** Keeps the names at their size on a screen `height` CSS pixels high, seen at `fov` degrees. */
  setScreen(height: number, fov: number): void {
    this.pixel = (2 * Math.tan((fov * Math.PI) / 360)) / height;
    this.draw();
  }

  dispose(): void {
    this.set([], new Box3());
  }

  private draw(): void {
    this.clear();
    const box = this.box;
    const size = box.getSize(new Vector3()).length();
    for (const { frame, label, accent } of this.marks) {
      const color = accent ? this.colors.accent : this.colors.plain;
      const group = new Group();
      const [lines, at] = outline(frame, box, size);
      const geometry = new BufferGeometry().setFromPoints(lines);
      const material =
        frame.kind === 'point'
          ? new LineBasicMaterial({ color })
          : new LineDashedMaterial({ color, dashSize: size * DASH, gapSize: size * DASH * 0.6 });
      const drawn = new LineSegments(geometry, over(material));
      if (frame.kind !== 'point') drawn.computeLineDistances();
      group.add(drawn);
      if (frame.kind === 'plane') {
        const [a, b, , c, , d] = lines as [Vector3, Vector3, Vector3, Vector3, Vector3, Vector3];
        const sheet = new BufferGeometry().setFromPoints([a, b, c, d]);
        sheet.setIndex(new BufferAttribute(new Uint16Array([0, 1, 2, 0, 2, 3]), 1));
        group.add(new Mesh(sheet, new MeshBasicMaterial({ color, side: DoubleSide, transparent: true, opacity: 0.06, depthWrite: false })));
      }
      const name = label === null ? null : nameSprite(label, color, this.colors.behind, this.pixel);
      if (name) {
        name.position.copy(at);
        group.add(name);
      }
      for (const child of group.children) child.renderOrder = child instanceof Sprite ? ORDER + 1 : ORDER;
      this.group.add(group);
    }
  }

  private clear(): void {
    this.group.traverse((object) => {
      if (object instanceof Sprite) {
        object.material.map?.dispose();
        object.material.dispose();
      } else if (object instanceof LineSegments || object instanceof Mesh) {
        object.geometry.dispose();
        (object.material as Material).dispose();
      }
    });
    this.group.clear();
  }
}

/** Drawn over the model: an axle shows through its wheels. */
function over<M extends Material>(material: M): M {
  material.transparent = true;
  material.opacity = 0.85;
  material.depthTest = false;
  return material;
}

/** `box` grown around its middle to at least `least` mm along each axis. */
function atLeast(box: Box3, least: number): Box3 {
  const size = box.getSize(new Vector3());
  const grow = (n: number) => Math.max(least - n, 0) / 2;
  return box.clone().expandByVector(new Vector3(grow(size.x), grow(size.y), grow(size.z)));
}

/** The line segments of `frame`, as pairs of points, and where its name goes. */
function outline(frame: Frame, box: Box3, size: number): [Vector3[], Vector3] {
  const point = new Vector3(...frame.point);
  if (frame.kind === 'point' || !frame.direction) {
    const arm = size * CROSS;
    const arms = [new Vector3(arm, 0, 0), new Vector3(0, arm, 0), new Vector3(0, 0, arm)];
    return [arms.flatMap((v) => [point.clone().sub(v), point.clone().add(v)]), point];
  }
  const direction = new Vector3(...frame.direction);
  if (frame.kind === 'axis') {
    const [low, high] = span(box, point, direction, size);
    return [[low, high], high];
  }
  // The sheet lies along the two of X, Y and Z the plane looks least along.
  const axes = [new Vector3(1, 0, 0), new Vector3(0, 1, 0), new Vector3(0, 0, 1)];
  const away = Math.max(...axes.map((axis) => Math.abs(axis.dot(direction))));
  const [u, v] = axes.filter((axis) => Math.abs(axis.dot(direction)) !== away) as [Vector3, Vector3];
  const corner = (along: number, across: number) =>
    span(box, point, u, size)[along]!.clone().add(span(box, point, v, size)[across]!).sub(point);
  const [a, b, c, d] = [corner(0, 0), corner(1, 0), corner(1, 1), corner(0, 1)];
  // An upright sheet has its name at the top; a level one at the corner away
  // from the far ends of the axes, where their names are.
  return [[a, b, b, c, c, d, d, a], v.z === 1 ? d : a];
}

/** Where the line through `point` along `direction` enters and leaves `box`, a little further out. */
function span(box: Box3, point: Vector3, direction: Vector3, size: number): [Vector3, Vector3] {
  let [low, high] = [Infinity, -Infinity];
  for (let corner = 0; corner < 8; corner += 1) {
    const at = new Vector3(corner & 1 ? box.max.x : box.min.x, corner & 2 ? box.max.y : box.min.y, corner & 4 ? box.max.z : box.min.z);
    const along = at.sub(point).dot(direction);
    [low, high] = [Math.min(low, along), Math.max(high, along)];
  }
  const past = Math.min((high - low) * REACH, size * REACH);
  return [point.clone().addScaledVector(direction, low - past), point.clone().addScaledVector(direction, high + past)];
}

/** `text` as a picture that keeps its size on the screen, or `null` where nothing can draw it. */
function nameSprite(text: string, color: string, behind: string, pixel: number): Sprite | null {
  if (typeof document === 'undefined') return null;
  const canvas = document.createElement('canvas');
  const context = canvas.getContext('2d');
  if (!context) return null;
  const font = `500 ${LABEL_PX * LABEL_SCALE}px "Segoe UI", system-ui, sans-serif`;
  context.font = font;
  const height = Math.ceil(LABEL_PX * LABEL_SCALE * 1.5);
  const margin = 4 * LABEL_SCALE;
  canvas.width = Math.ceil(context.measureText(text).width) + 2 * margin;
  canvas.height = height;
  // Sizing the canvas cleared its state.
  context.font = font;
  context.globalAlpha = 0.8;
  context.fillStyle = behind;
  context.beginPath();
  context.roundRect(0, 0, canvas.width, height, margin);
  context.fill();
  context.globalAlpha = 1;
  context.fillStyle = color;
  context.textBaseline = 'middle';
  context.fillText(text, margin, height / 2);
  const map = new CanvasTexture(canvas);
  map.colorSpace = SRGBColorSpace;
  const material = new SpriteMaterial({ map, depthTest: false, depthWrite: false, sizeAttenuation: false });
  const sprite = new Sprite(material);
  sprite.scale.set((canvas.width / LABEL_SCALE) * pixel, (height / LABEL_SCALE) * pixel, 1);
  // Beside the end of its line, not over it.
  sprite.center.set(-6 / (canvas.width / LABEL_SCALE), 0.5);
  return sprite;
}
