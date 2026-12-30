// The lines the user traced on blueprints (F-700, F-101;
// docs/architecture.md, "Files brought in"): each as the core curved it, over
// the model and the image, the points of the one being traced, and how far a
// body is from the lines it follows, at the place where that is most. The
// layer lives apart from the scene so that it can be tested without WebGL.
import { CanvasTexture, Group, Sprite, SpriteMaterial, SRGBColorSpace, Vector3 } from 'three';
import { LineMaterial } from 'three/addons/lines/LineMaterial.js';
import { LineSegments2 } from 'three/addons/lines/LineSegments2.js';
import { LineSegmentsGeometry } from 'three/addons/lines/LineSegmentsGeometry.js';
import type { Sheet, Vec3 } from '../core';
import { placeOf, type Px } from './blueprints';
import { clearDrawn, nameSprite, pixelAt } from './label';

/** What the layer draws. */
export interface TraceDrawing {
  /** The lines, each by the places along it. One that `stands_out` is being traced or is picked. */
  lines: { along_mm: readonly Vec3[]; stands_out: boolean }[];
  /** The points of the line being traced, on its image; the core calls the `wrong` ones wrong, by their number. */
  dots: { sheet: Sheet; at: readonly Px[]; wrong: readonly number[] } | null;
  /** A place on a line and what to say there. */
  tags: { at_mm: Vec3; text: string }[];
}

export const NO_TRACES: TraceDrawing = { lines: [], dots: null, tags: [] };

export interface TraceColors {
  line: string;
  stands_out: string;
  wrong: string;
  /** Behind a line, a point and a text, so that each reads on a dark line of the drawing. */
  behind: string;
}

/** In CSS pixels: a line, the rim behind it, and a point. */
const LINE_PX = 2;
const RIM_PX = 5;
export const DOT_PX = 11;
const DOT_SCALE = 3;
/** Over the model and the marks of a blueprint: a line that a body covers is the one to compare it with. */
const ORDER = 7;

export class TraceLayer {
  /** What the scene draws. */
  readonly group = new Group();
  private drawing = NO_TRACES;
  private readonly rim = lineOf(RIM_PX, 0.75);
  private readonly line = lineOf(LINE_PX, 1);
  private readonly outstanding = lineOf(LINE_PX, 1);
  private colors: TraceColors = { line: '#5B6472', stands_out: '#2563EB', wrong: '#B45309', behind: '#FFFFFF' };
  private pixel = 1 / 1000;

  constructor() {
    this.group.name = 'traces';
    this.setColors(this.colors);
  }

  /** Draws `drawing` and nothing else. */
  set(drawing: TraceDrawing): void {
    this.drawing = drawing;
    this.draw();
  }

  /** What it draws, for tests. */
  get shown(): TraceDrawing {
    return this.drawing;
  }

  setColors(colors: TraceColors): void {
    this.colors = colors;
    this.rim.color.set(colors.behind);
    this.line.color.set(colors.line);
    this.outstanding.color.set(colors.stands_out);
    this.draw();
  }

  /** Keeps points and texts at their size on a screen `height` CSS pixels high, seen at `fov` degrees. */
  setScreen(height: number, fov: number): void {
    this.pixel = pixelAt(height, fov);
    this.draw();
  }

  dispose(): void {
    this.set(NO_TRACES);
    for (const material of [this.rim, this.line, this.outstanding]) material.dispose();
  }

  private draw(): void {
    clearDrawn(this.group);
    const { lines, dots, tags } = this.drawing;
    for (const { along_mm, stands_out } of lines) {
      if (along_mm.length < 2) continue;
      const pairs = along_mm.slice(1).flatMap((to, i) => [...along_mm[i]!, ...to]);
      for (const [material, order] of [[this.rim, ORDER], [stands_out ? this.outstanding : this.line, ORDER + (stands_out ? 2 : 1)]] as const) {
        const drawn = new LineSegments2(new LineSegmentsGeometry().setPositions(pairs), material);
        drawn.renderOrder = order;
        drawn.frustumCulled = false;
        this.group.add(drawn);
      }
    }
    if (dots) {
      const [plain, wrong] = [this.colors.stands_out, this.colors.wrong].map((color) => dotOf(color, this.colors.behind));
      dots.at.forEach((px, i) => {
        const look = dots.wrong.includes(i) ? wrong : plain;
        if (!look) return;
        const dot = new Sprite(look);
        dot.scale.set(DOT_PX * this.pixel, DOT_PX * this.pixel, 1);
        dot.position.copy(placeOf(dots.sheet, px));
        dot.renderOrder = ORDER + 3;
        this.group.add(dot);
      });
    }
    for (const { at_mm, text } of tags) {
      const at = new Vector3(...at_mm);
      const dot = dotOf(this.colors.stands_out, this.colors.behind);
      const name = nameSprite(text, this.colors.stands_out, this.colors.behind, this.pixel);
      if (!dot || !name) continue;
      const mark = new Sprite(dot);
      mark.scale.set(DOT_PX * this.pixel, DOT_PX * this.pixel, 1);
      for (const sprite of [mark, name]) {
        sprite.position.copy(at);
        sprite.renderOrder = ORDER + 4;
        this.group.add(sprite);
      }
    }
  }
}

function lineOf(linewidth: number, opacity: number): LineMaterial {
  return new LineMaterial({ linewidth, opacity, transparent: true, depthTest: false, depthWrite: false });
}

/** A round point with a light rim that keeps its size on the screen, or `null` where nothing can draw it. */
function dotOf(color: string, behind: string): SpriteMaterial | null {
  if (typeof document === 'undefined') return null;
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = DOT_PX * DOT_SCALE;
  const pen = canvas.getContext('2d');
  if (!pen) return null;
  pen.scale(DOT_SCALE, DOT_SCALE);
  for (const [radius, style] of [[DOT_PX / 2, behind], [DOT_PX / 2 - 1.5, color]] as const) {
    pen.beginPath();
    pen.arc(DOT_PX / 2, DOT_PX / 2, radius, 0, 2 * Math.PI);
    pen.fillStyle = style;
    pen.fill();
  }
  const map = new CanvasTexture(canvas);
  map.colorSpace = SRGBColorSpace;
  return new SpriteMaterial({ map, depthTest: false, depthWrite: false, sizeAttenuation: false });
}
