// The blueprints in the viewport (F-700, F-704; docs/architecture.md,
// "Files brought in"): each image on its plane, at the size and the place
// the core worked out, and the two points a blueprint's size goes by while
// its form is open. An image hides nothing: what stands in front of it shows
// as always, and what lies behind it shows through as far as the user wants.
// The layer lives apart from the scene so that it can be tested without
// WebGL.
import {
  Box3,
  BufferAttribute,
  BufferGeometry,
  CanvasTexture,
  DoubleSide,
  Group,
  LineBasicMaterial,
  LineSegments,
  Mesh,
  MeshBasicMaterial,
  Sprite,
  SpriteMaterial,
  SRGBColorSpace,
  Texture,
  Vector3,
} from 'three';
import type { Sheet } from '../core';
import { clearDrawn, pixelAt } from './label';

/** A point of an image, in pixels from its left and top edge. */
export type Px = [number, number];

/** One image as the layer draws it. */
export interface SheetDrawing {
  id: string;
  /** Names the picture among those the layer was given. */
  file: string;
  sheet: Sheet;
  /** How wide and high the image is. */
  size_px: [number, number];
  opacity_pct: number;
  /** The two points its size goes by, or `null` while its form is not open. */
  points: [Px | null, Px | null] | null;
}

/** A picture the graphics card can take. */
export type SheetImage = ImageBitmap | HTMLCanvasElement;

/** The marks of the two points: how large they are, in CSS pixels, and how sharp. */
const MARK_PX = 27;
const MARK_SCALE = 3;
/** Drawn over the model: the points lie on the image, which a part may hide. */
const MARK_ORDER = 5;

/** A corner of the image, or any other point of it, in mm. */
export function placeOf({ corner_mm, right, down, mm_per_px }: Sheet, [x, y]: Px): Vector3 {
  return new Vector3(...corner_mm)
    .addScaledVector(new Vector3(...right), x * mm_per_px)
    .addScaledVector(new Vector3(...down), y * mm_per_px);
}

/** The way the image faces whoever reads it. */
export function facingOf({ right, down }: Sheet): Vector3 {
  return new Vector3(...down).cross(new Vector3(...right));
}

/** Where the ray from `eye` along `way` meets the image, in its pixels, and how far away that is, or `null` where it misses it. */
export function meets({ sheet, size_px: [wide, high] }: Pick<SheetDrawing, 'sheet' | 'size_px'>, eye: Vector3, way: Vector3): { px: Px; distance: number } | null {
  const facing = facingOf(sheet);
  const towards = way.dot(facing);
  // Seen from its edge, an image is a line.
  if (Math.abs(towards) < 1e-6) return null;
  const corner = new Vector3(...sheet.corner_mm);
  const distance = corner.clone().sub(eye).dot(facing) / towards;
  if (distance <= 0) return null;
  const at = eye.clone().addScaledVector(way, distance).sub(corner);
  const px: Px = [at.dot(new Vector3(...sheet.right)) / sheet.mm_per_px, at.dot(new Vector3(...sheet.down)) / sheet.mm_per_px];
  return px[0] >= 0 && px[1] >= 0 && px[0] <= wide && px[1] <= high ? { px, distance } : null;
}

/** The most pixels of an image the view draws: a scan of a whole sheet would fill a small graphics card. */
const MOST_PIXELS = 32e6;

/** By how much a picture of `wide` by `high` pixels is made smaller, for a card that takes `side` pixels along an edge. */
export function shrink([wide, high]: [number, number], side: number): number {
  return Math.min(1, side / Math.max(wide, high), Math.sqrt(MOST_PIXELS / (wide * high)));
}

export class BlueprintLayer {
  /** What the scene draws. */
  readonly group = new Group();
  private drawings: SheetDrawing[] = [];
  /** The pictures on the graphics card, by file. */
  private readonly textures = new Map<string, Texture>();
  private colors = { mark: '#2563EB', behind: '#FFFFFF' };
  private pixel = 1 / 1000;

  constructor() {
    this.group.name = 'blueprints';
  }

  /**
   * Draws `drawings` and nothing else, each with its picture of `images`. An
   * image whose picture is not there yet, or never comes, is left out.
   */
  set(drawings: SheetDrawing[], images: ReadonlyMap<string, SheetImage>): void {
    this.drawings = drawings.filter(({ file }) => images.has(file));
    const used = new Set(this.drawings.map(({ file }) => file));
    for (const [file, texture] of this.textures) {
      if (used.has(file) && texture.image === images.get(file)) continue;
      texture.dispose();
      this.textures.delete(file);
    }
    for (const file of used) {
      if (!this.textures.has(file)) this.textures.set(file, textureOf(images.get(file)!));
    }
    this.draw();
  }

  /** The images in view, by their ids. */
  get shown(): SheetDrawing[] {
    return this.drawings;
  }

  /** What they reach over, to look at while no part shows. */
  get box(): Box3 {
    const box = new Box3();
    for (const drawing of this.drawings) for (const corner of cornersOf(drawing)) box.expandByPoint(corner);
    return box;
  }

  setColors(mark: string, behind: string): void {
    this.colors = { mark, behind };
    this.draw();
  }

  /** Keeps the marks at their size on a screen `height` CSS pixels high, seen at `fov` degrees. */
  setScreen(height: number, fov: number): void {
    this.pixel = pixelAt(height, fov);
    this.draw();
  }

  /** The nearest image the ray from `eye` along `way` meets, and where. */
  meet(eye: Vector3, way: Vector3): { id: string; px: Px; distance: number } | null {
    return this.drawings
      .flatMap((drawing) => {
        const met = meets(drawing, eye, way);
        return met ? [{ id: drawing.id, ...met }] : [];
      })
      .reduce<{ id: string; px: Px; distance: number } | null>((nearest, met) => (nearest && nearest.distance <= met.distance ? nearest : met), null);
  }

  dispose(): void {
    this.set([], new Map());
  }

  private draw(): void {
    clearDrawn(this.group);
    for (const drawing of this.drawings) {
      const [a, b, c, d] = cornersOf(drawing) as [Vector3, Vector3, Vector3, Vector3];
      const geometry = new BufferGeometry().setFromPoints([a, b, c, d]);
      // The picture's first row is at the top.
      geometry.setAttribute('uv', new BufferAttribute(new Float32Array([0, 0, 1, 0, 1, 1, 0, 1]), 2));
      geometry.setIndex([0, 2, 1, 0, 3, 2]);
      const image = new Mesh(
        geometry,
        new MeshBasicMaterial({
          map: this.textures.get(drawing.file)!,
          side: DoubleSide,
          transparent: true,
          opacity: drawing.opacity_pct / 100,
          depthWrite: false,
          toneMapped: false,
          // A face in the plane of the image shows and the image does not.
          polygonOffset: true,
          polygonOffsetFactor: 2,
          polygonOffsetUnits: 2,
        }),
      );
      image.name = drawing.id;
      this.group.add(image);
      if (drawing.points) this.drawPoints(drawing.sheet, drawing.points);
    }
  }

  /** The points as crosses with their number, and the line whose length the user knows. */
  private drawPoints(sheet: Sheet, points: [Px | null, Px | null]): void {
    const at = points.map((px) => px && placeOf(sheet, px));
    if (at[0] && at[1]) {
      const line = new LineSegments(new BufferGeometry().setFromPoints([at[0], at[1]]), new LineBasicMaterial({ color: this.colors.mark, depthTest: false, transparent: true }));
      line.renderOrder = MARK_ORDER;
      this.group.add(line);
    }
    at.forEach((point, i) => {
      const mark = point && crossSprite(String(i + 1), this.colors.mark, this.colors.behind, this.pixel);
      if (!mark) return;
      mark.position.copy(point);
      mark.renderOrder = MARK_ORDER + 1;
      this.group.add(mark);
    });
  }
}

/** The corners from the image's left and top, clockwise as it is read. */
function cornersOf({ sheet, size_px: [wide, high] }: SheetDrawing): Vector3[] {
  return ([[0, 0], [wide, 0], [wide, high], [0, high]] as Px[]).map((px) => placeOf(sheet, px));
}

function textureOf(image: SheetImage): Texture {
  const texture = new Texture(image);
  texture.colorSpace = SRGBColorSpace;
  // An ImageBitmap cannot be flipped on its way to the card, so none is.
  texture.flipY = false;
  texture.anisotropy = 8;
  texture.needsUpdate = true;
  return texture;
}

/** A cross that keeps its size on the screen, open in the middle where the point is, with `text` beside it. `null` where nothing can draw it. */
function crossSprite(text: string, color: string, behind: string, pixel: number): Sprite | null {
  if (typeof document === 'undefined') return null;
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = MARK_PX * MARK_SCALE;
  const pen = canvas.getContext('2d');
  if (!pen) return null;
  pen.scale(MARK_SCALE, MARK_SCALE);
  const middle = MARK_PX / 2;
  const arms = new Path2D(`M${middle} 0V${middle - 3}M${middle} ${middle + 3}V${MARK_PX}M0 ${middle}H${middle - 3}M${middle + 3} ${middle}H${MARK_PX}`);
  // A light rim, so the cross reads on a dark line of the drawing.
  for (const [width, style] of [[4, behind], [1.5, color]] as const) {
    pen.lineWidth = width;
    pen.strokeStyle = style;
    pen.stroke(arms);
  }
  pen.font = '600 10px "Segoe UI", system-ui, sans-serif';
  pen.lineWidth = 3;
  pen.strokeStyle = behind;
  pen.strokeText(text, middle + 4, middle - 4);
  pen.fillStyle = color;
  pen.fillText(text, middle + 4, middle - 4);
  const map = new CanvasTexture(canvas);
  map.colorSpace = SRGBColorSpace;
  const sprite = new Sprite(new SpriteMaterial({ map, depthTest: false, depthWrite: false, sizeAttenuation: false }));
  sprite.scale.set(MARK_PX * pixel, MARK_PX * pixel, 1);
  return sprite;
}
