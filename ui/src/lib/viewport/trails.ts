// Where each part of an assembly that is apart comes from (F-109): a dashed
// line from the spot it came off to where it is drawn. It takes no click and
// lives apart from the scene so that it can be tested without WebGL.
import { BufferAttribute, BufferGeometry, LineDashedMaterial, LineSegments } from 'three';
import type { Spread } from './apart.svelte';

/** The dashes, as a share of the size of the whole. */
const DASH = 1 / 90;

export class TrailLayer {
  private readonly material = new LineDashedMaterial({ transparent: true, opacity: 0.8 });
  /** What the scene draws. */
  readonly lines = new LineSegments(new BufferGeometry(), this.material);

  constructor() {
    this.lines.name = 'trails';
    this.lines.visible = false;
    // The lines change with every step of the slider: whether they are in view is not worth working out.
    this.lines.frustumCulled = false;
  }

  /** Draws the way of each of `spreads` as far as `share` of it, for a model `size` mm across. */
  set(spreads: Spread[], share: number, size: number): void {
    const points = spreads
      .filter(({ by, from }) => by.some((x, i) => x !== from[i]))
      .flatMap(({ by, from, middle }) => [from, by].flatMap((way) => middle.map((x, i) => x + share * way[i]!)));
    this.lines.visible = points.length > 0 && share > 0;
    this.lines.geometry.dispose();
    this.lines.geometry = new BufferGeometry();
    this.lines.geometry.setAttribute('position', new BufferAttribute(Float32Array.from(points), 3));
    this.material.dashSize = size * DASH;
    this.material.gapSize = size * DASH * 0.7;
    if (points.length > 0) this.lines.computeLineDistances();
  }

  /** How many lines it draws. */
  get size(): number {
    return this.lines.visible ? this.lines.geometry.getAttribute('position').count / 2 : 0;
  }

  setColor(color: string): void {
    this.material.color.set(color);
  }

  dispose(): void {
    this.lines.geometry.dispose();
    this.material.dispose();
  }
}
