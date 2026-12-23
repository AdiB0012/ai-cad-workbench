// The print plate under a part in Print prep (F-801, F-802,
// docs/architecture.md, "Viewport"): its printable area as a sheet in 10 mm
// squares with its lengths, the margin to keep free as a dashed line, and
// each exclusion zone tinted, with its name. The core says where all of it
// is, in the plate's own coordinates: X and Y from the front-left corner, Z
// up. It cannot be picked. It lives apart from the scene so that it can be
// tested without WebGL.
import { Box3, BufferAttribute, BufferGeometry, Group, LineBasicMaterial, LineDashedMaterial, LineSegments, Mesh, MeshBasicMaterial, Sprite, Vector3 } from 'three';
import type { PlateArea } from '../core';
import { clearDrawn, nameSprite, pixelAt } from './label';

/** What the layer draws: the plate, and its lengths along X and Y in words. */
export interface PlateDrawing {
  area: PlateArea;
  lengths: [string, string];
}

export interface PlateColors {
  sheet: string;
  grid: string;
  edge: string;
  zone: string;
  text: string;
  /** The plate behind a name. */
  behind: string;
}

const GRID_STEP_MM = 10;

/** The sheet lies this far below the part, so the two never fight for a pixel. */
const BELOW_MM = 0.05;

/** The sheet first and the zones on it, all behind the part. */
const SHEET = -4;
const GRID = -3;
const ZONE = -2;
const EDGE = -1;
/** The names over the part. */
const NAMES = 5;

export class PlateLayer {
  /** What the scene draws. */
  readonly group = new Group();
  private drawing: PlateDrawing | null = null;
  private colors: PlateColors = { sheet: '#FFFFFF', grid: '#D9D9DE', edge: '#8A8A93', zone: '#DC2626', text: '#62626B', behind: '#FFFFFF' };
  private pixel = 1 / 1000;

  constructor() {
    this.group.name = 'plate';
  }

  /** Draws `drawing`, or nothing for `null`. */
  set(drawing: PlateDrawing | null): void {
    this.drawing = drawing;
    this.draw();
  }

  get shown(): boolean {
    return this.drawing !== null;
  }

  /** The printable area, flat on the plate; empty without one. */
  get box(): Box3 {
    if (!this.drawing) return new Box3();
    const [x, y] = this.drawing.area.size_mm;
    return new Box3(new Vector3(0, 0, 0), new Vector3(x, y, 0));
  }

  setColors(colors: PlateColors): void {
    this.colors = colors;
    this.draw();
  }

  /** Keeps the names at their size on a screen `height` CSS pixels high, seen at `fov` degrees. */
  setScreen(height: number, fov: number): void {
    this.pixel = pixelAt(height, fov);
    this.draw();
  }

  dispose(): void {
    this.set(null);
  }

  private draw(): void {
    clearDrawn(this.group);
    if (!this.drawing) return;
    const { area, lengths } = this.drawing;
    const { sheet, grid, edge, zone, text, behind } = this.colors;
    const [x, y] = area.size_mm;
    const margin = area.edge_margin_mm;
    this.group.add(rectangle([0, 0], [x, y], sheet, 0.55, SHEET));
    this.group.add(lines(squares(x, y), new LineBasicMaterial({ color: grid }), GRID));
    for (const { name, min_mm, max_mm } of area.zones) {
      this.group.add(rectangle(min_mm, max_mm, zone, 0.28, ZONE));
      this.group.add(lines(outline(min_mm, max_mm), new LineBasicMaterial({ color: zone }), EDGE));
      this.name(name, zone, behind, max_mm[0], (min_mm[1] + max_mm[1]) / 2);
    }
    if (margin > 0) {
      const free = lines(outline([margin, margin], [x - margin, y - margin]), new LineDashedMaterial({ color: edge, dashSize: 4, gapSize: 3 }), EDGE);
      free.computeLineDistances();
      this.group.add(free);
    }
    this.group.add(lines(outline([0, 0], [x, y]), new LineBasicMaterial({ color: edge }), EDGE));
    this.name(lengths[0], text, behind, x / 2, 0, true);
    this.name(lengths[1], text, behind, x, y / 2, true);
  }

  private name(words: string, color: string, behind: string, x: number, y: number, centred = false): void {
    const sprite = nameSprite(words, color, behind, this.pixel, centred);
    if (!sprite) return;
    sprite.position.set(x, y, 0);
    sprite.renderOrder = NAMES;
    this.group.add(sprite);
  }

  /** How many names it draws, for tests. */
  get names(): number {
    return this.group.children.filter((child) => child instanceof Sprite).length;
  }
}

type Corner = readonly [number, number];

function points(at: Corner[]): BufferGeometry {
  return new BufferGeometry().setFromPoints(at.map(([x, y]) => new Vector3(x, y, -BELOW_MM)));
}

/** A tinted rectangle that shows from above only: from below the part does. */
function rectangle([x0, y0]: Corner, [x1, y1]: Corner, color: string, opacity: number, order: number): Mesh {
  const geometry = points([
    [x0, y0],
    [x1, y0],
    [x1, y1],
    [x0, y1],
  ]);
  geometry.setIndex(new BufferAttribute(new Uint16Array([0, 1, 2, 0, 2, 3]), 1));
  const mesh = new Mesh(geometry, new MeshBasicMaterial({ color, transparent: true, opacity, depthWrite: false }));
  mesh.renderOrder = order;
  return mesh;
}

function lines(at: Corner[], material: LineBasicMaterial | LineDashedMaterial, order: number): LineSegments {
  // Drawn with the sheet, in the order given here.
  material.transparent = true;
  const drawn = new LineSegments(points(at), material);
  drawn.renderOrder = order;
  return drawn;
}

function outline([x0, y0]: Corner, [x1, y1]: Corner): Corner[] {
  return [
    [x0, y0],
    [x1, y0],
    [x1, y0],
    [x1, y1],
    [x1, y1],
    [x0, y1],
    [x0, y1],
    [x0, y0],
  ];
}

/** The lines between the edges of a sheet of `x` by `y` mm, one every 10 mm from the corner. */
function squares(x: number, y: number): Corner[] {
  const at: Corner[] = [];
  for (let along = GRID_STEP_MM; along < x; along += GRID_STEP_MM) at.push([along, 0], [along, y]);
  for (let along = GRID_STEP_MM; along < y; along += GRID_STEP_MM) at.push([0, along], [x, along]);
  return at;
}
