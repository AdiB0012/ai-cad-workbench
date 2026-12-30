// What Analyze mode draws over the model (F-600, docs/architecture.md,
// "Viewport"): where it balances, as the quartered circle drawings mark a
// centre of mass with; which way it prints; which of two parts beside
// each other is which; and the way of each cable. The core says where each one
// is. None can be picked.
import { BufferGeometry, CanvasTexture, Group, LineBasicMaterial, LineDashedMaterial, LineSegments, type Material, Sprite, SpriteMaterial, SRGBColorSpace, Vector3 } from 'three';
import { LineMaterial } from 'three/addons/lines/LineMaterial.js';
import { LineSegments2 } from 'three/addons/lines/LineSegments2.js';
import { LineSegmentsGeometry } from 'three/addons/lines/LineSegmentsGeometry.js';
import type { Vec3 } from '../core';
import { clearDrawn, nameSprite, pixelAt } from './label';

export interface Marks {
  /** The centre of mass with its name, and how low what it is the centre of reaches. */
  centre: { at: Vec3; bottom: number; label: string } | null;
  /** The direction a part prints in, with its name, drawn beside the box of the part. */
  up: { way: Vec3; label: string; min: Vec3; size: Vec3 } | null;
  /** A name over a part: at the middle of its top. Balance names what an axle carries, where its load goes into the ground (F-406). */
  tags: { at: Vec3; label: string }[];
  /** The way of each cable, corner by corner (F-406). */
  ways: Vec3[][];
}

export const NO_MARKS: Marks = { centre: null, up: null, tags: [], ways: [] };

/** The symbol's width on the screen, in CSS pixels, and how sharp it is drawn. */
const SYMBOL_PX = 22;
const SYMBOL_SCALE = 3;
/** The arms of the cross on the ground below the centre, and the arrow, as shares of what is in view. */
const FOOT = 1 / 40;
const ARROW = 0.28;
/** The arrow stands this share of the part's size beside it, and its head is this share of it. */
const BESIDE = 0.07;
const HEAD = 0.2;
/** How wide the way of a cable is, in CSS pixels, without its rim. */
const WAY_PX = 2.5;

/** Drawn over the model, the symbol and the names last. */
const LINES = 3;
const NAMES = 5;

export class MarkLayer {
  /** What the scene draws. */
  readonly group = new Group();
  private marks: Marks = NO_MARKS;
  private colors = { ink: '#18181B', line: '#62626B', behind: '#FFFFFF' };
  private pixel = 1 / 1000;

  constructor() {
    this.group.name = 'marks';
  }

  /** Draws `marks` and nothing else. */
  set(marks: Marks): void {
    this.marks = marks;
    this.draw();
  }

  /** What it draws, for tests. */
  get shown(): Marks {
    return this.marks;
  }

  /** `behind` is the colour of the plate a name stands on, and of the light quarters. */
  setColors(ink: string, line: string, behind: string): void {
    this.colors = { ink, line, behind };
    this.draw();
  }

  /** Keeps the symbol and the names at their size on a screen `height` CSS pixels high, seen at `fov` degrees. */
  setScreen(height: number, fov: number): void {
    this.pixel = pixelAt(height, fov);
    this.draw();
  }

  dispose(): void {
    this.set(NO_MARKS);
  }

  private draw(): void {
    clearDrawn(this.group);
    const { centre, up, tags, ways } = this.marks;
    for (const way of ways) this.drawWay(way);
    if (centre) this.drawCentre(new Vector3(...centre.at), centre.bottom, centre.label);
    if (up) this.drawArrow(up);
    for (const { at, label } of tags) this.name(label, new Vector3(...at), 'above');
  }

  /** The way of a cable. It runs through and behind dark components, so it has a light rim as the symbol does. */
  private drawWay(way: Vec3[]): void {
    const steps = way.slice(1).flatMap((to, i) => [...way[i]!, ...to]);
    if (steps.length === 0) return;
    const { ink, behind } = this.colors;
    for (const [color, linewidth] of [[behind, WAY_PX + 3], [ink, WAY_PX]] as const) {
      const drawn = new LineSegments2(new LineSegmentsGeometry().setPositions(steps), over(new LineMaterial({ color, linewidth })));
      drawn.renderOrder = LINES;
      this.group.add(drawn);
    }
  }

  /** The symbol, and the line down to the ground below it: a point in the air says little about where it is. */
  private drawCentre(at: Vector3, bottom: number, label: string): void {
    const { line } = this.colors;
    const foot = new Vector3(at.x, at.y, Math.min(bottom, at.z));
    const high = at.z - foot.z;
    if (high > 0) {
      const dash = high / 15;
      this.lines([at, foot], new LineDashedMaterial({ color: line, dashSize: dash, gapSize: 0.7 * dash })).computeLineDistances();
      const arm = Math.max(high * FOOT * 4, 1);
      const [x, y] = [new Vector3(arm, 0, 0), new Vector3(0, arm, 0)];
      this.lines([foot.clone().sub(x), foot.clone().add(x), foot.clone().sub(y), foot.clone().add(y)], new LineBasicMaterial({ color: line }));
    }
    const symbol = symbolSprite(this.colors.ink, this.colors.behind, this.pixel);
    if (symbol) {
      symbol.position.copy(at);
      symbol.renderOrder = NAMES;
      this.group.add(symbol);
    }
    this.name(label, at, 'beside');
  }

  /** The arrow along the way the part prints, from beside its lowest corner. */
  private drawArrow({ way, label, min, size }: NonNullable<Marks['up']>): void {
    const up = new Vector3(...way);
    const [low, box] = [new Vector3(...min), new Vector3(...size)];
    const reach = box.length();
    const from = new Vector3();
    for (const axis of ['x', 'y', 'z'] as const) {
      const along = up[axis];
      // Along the way it starts where the part does, and to the sides it stands clear of it.
      from[axis] = along < -0.01 ? low[axis] + box[axis] : low[axis];
      if (Math.abs(along) < 0.5) from[axis] -= reach * BESIDE;
    }
    const length = reach * ARROW;
    const to = from.clone().addScaledVector(up, length);
    const aside = new Vector3(0, 0, 1).cross(up);
    if (aside.lengthSq() < 1e-6) aside.set(1, 0, 0);
    aside.normalize();
    const across = up.clone().cross(aside);
    const neck = from.clone().addScaledVector(up, length * (1 - HEAD));
    const barbs = [aside, aside.clone().negate(), across, across.clone().negate()].flatMap((side) => [
      to,
      neck.clone().addScaledVector(side, length * HEAD * 0.4),
    ]);
    this.lines([from, to, ...barbs], new LineBasicMaterial({ color: this.colors.ink }));
    this.name(label, to, 'above');
  }

  private lines(points: Vector3[], material: LineBasicMaterial | LineDashedMaterial): LineSegments {
    const drawn = new LineSegments(new BufferGeometry().setFromPoints(points), over(material));
    drawn.renderOrder = LINES;
    this.group.add(drawn);
    return drawn;
  }

  private name(label: string, at: Vector3, where: 'above' | 'beside'): void {
    const sprite = nameSprite(label, this.colors.ink, this.colors.behind, this.pixel, where === 'above');
    if (!sprite) return;
    // Clear of the symbol beside it, or of what it stands over.
    if (where === 'above') sprite.center.set(0.5, -0.5);
    else sprite.center.x *= SYMBOL_PX / 8;
    sprite.position.copy(at);
    sprite.renderOrder = NAMES;
    this.group.add(sprite);
  }
}

/** Drawn over the model: a centre of mass lies inside it. */
function over<M extends Material>(material: M): M {
  material.transparent = true;
  material.depthTest = false;
  return material;
}

/** The circle in quarters, two of them filled, that keeps its size on the screen; `null` where nothing can draw it. */
function symbolSprite(ink: string, light: string, pixel: number): Sprite | null {
  if (typeof document === 'undefined') return null;
  const canvas = document.createElement('canvas');
  const side = SYMBOL_PX * SYMBOL_SCALE;
  canvas.width = side;
  canvas.height = side;
  const context = canvas.getContext('2d');
  if (!context) return null;
  const [middle, line] = [side / 2, 2 * SYMBOL_SCALE];
  const radius = middle - line;
  const disc = (from: number, to: number, color: string) => {
    context.beginPath();
    context.moveTo(middle, middle);
    context.arc(middle, middle, radius, from, to);
    context.closePath();
    context.fillStyle = color;
    context.fill();
  };
  // A light rim keeps the symbol clear of a dark part.
  context.beginPath();
  context.arc(middle, middle, radius + line / 2, 0, 2 * Math.PI);
  context.fillStyle = light;
  context.fill();
  disc(-Math.PI / 2, 0, ink);
  disc(Math.PI / 2, Math.PI, ink);
  context.beginPath();
  context.arc(middle, middle, radius, 0, 2 * Math.PI);
  context.lineWidth = line * 0.75;
  context.strokeStyle = ink;
  context.stroke();
  const map = new CanvasTexture(canvas);
  map.colorSpace = SRGBColorSpace;
  const sprite = new Sprite(new SpriteMaterial({ map, depthTest: false, depthWrite: false, sizeAttenuation: false }));
  sprite.scale.set(SYMBOL_PX * pixel, SYMBOL_PX * pixel, 1);
  return sprite;
}
