// The section view as the window holds it (F-109, docs/architecture.md,
// "Section view"): where the plane stands, whether the next click on the
// model sets it, and what it goes through. Only a view setting: nothing of
// it reaches the model (AD-01).
import type { Vec3 } from '../core';
import type { FaceShape } from './face-shape';
import type { ViewportScene } from './scene';
import { at, axisOf, flipped, kept, type Axis, type Section, sectionAt, share, sideTowards, snapped, stepFor, wayOf } from './section';

export class Cutting {
  /** The cut, or `null` while the model shows whole. */
  section = $state.raw<Section | null>(null);
  /** From where to where what shows reaches along the cut's way, in mm. */
  extent = $state.raw<[number, number] | null>(null);
  /** The next click on the model sets the plane to a face or an axis. */
  placing = $state(false);
  /** The last such click was on a face with neither. */
  refused = $state(false);
  /** The bodies the plane goes through, by their keys in the scene. */
  through = $state.raw<string[]>([]);

  /** How far one step of the slider, the handle or a key moves the plane, in mm. */
  get step(): number {
    return this.extent ? stepFor(this.extent[1] - this.extent[0]) : 1;
  }

  /**
   * Cuts across `axis`, at the share of the model the last cut had, so
   * stepping through X, Y and Z keeps it in place; a new cut goes through
   * the middle. The side the viewer looks from is hidden.
   */
  across(scene: ViewportScene, axis: Axis): void {
    const part = this.section && this.extent ? share(this.section.at, this.extent) : 0.5;
    const way = wayOf(axis);
    const span = scene.extentAlong(way);
    this.extent = span;
    this.section = span ? { way, at: at(part, span), hidden: sideTowards(way, scene.towards) } : null;
  }

  /** Moves the plane to `to` along its way, on the slider's steps and inside the model. */
  move(to: number): void {
    if (this.section && this.extent) this.section = { ...this.section, at: snapped(to, this.extent) };
  }

  /** Hides the other side. */
  flip(): void {
    if (this.section) this.section = flipped(this.section);
  }

  close(): void {
    this.section = null;
    this.placing = false;
    this.refused = false;
  }

  /** Sets the plane to `shape`: on a flat face, or through the axis of a round one. Without a shape the click counts as refused. */
  place(scene: ViewportScene, shape: FaceShape | null): void {
    this.refused = shape === null;
    if (!shape) return;
    this.section = shape.kind === 'flat' ? sectionAt(shape.point, shape.normal) : sectionAt(shape.point, acrossAxis(shape.axis, scene.towards));
    this.extent = scene.extentAlong(this.section.way);
    this.placing = false;
  }

  /**
   * After the model or what shows of it changed: the cut stays where it was,
   * inside what shows, and ends with it. Where the parts `moved`, as into
   * another mode or on the plate, which holds each part in its middle, it
   * keeps its share of what shows instead: its old place could hide all of it.
   */
  follow(scene: ViewportScene, moved: boolean): void {
    const { section, extent } = this;
    if (!section) return;
    const span = scene.extentAlong(section.way);
    this.extent = span;
    if (!span) {
      this.close();
      return;
    }
    const now = moved && extent ? at(share(section.at, extent), span) : kept(section.at, span);
    if (now !== section.at) this.section = { ...section, at: now };
  }

  /** The cut as the tests read it: its axis or its way, and where it stands. */
  get name(): string | undefined {
    const { section } = this;
    return section ? `${axisOf(section) ?? section.way.map((c) => c.toFixed(3)).join()}:${section.at.toFixed(2)}` : undefined;
  }
}

/** How much more a way has to look at the viewer to be taken before one that stands earlier in the list. */
const CLEARLY = 1e-3;

/**
 * The normal of the plane through `axis` that a viewer in the direction
 * `towards` looks at best: one of the model's axes where the plane can stand
 * across it, Y first, as a drawing cuts from the front.
 */
export function acrossAxis(axis: Vec3, towards: Vec3): Vec3 {
  const dot = (a: Vec3, b: Vec3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
  let best: Vec3 | null = null;
  for (const way of [[0, -1, 0], [1, 0, 0], [0, 0, 1]] as Vec3[]) {
    if (Math.abs(dot(way, axis)) > 1e-5) continue;
    if (!best || Math.abs(dot(way, towards)) > Math.abs(dot(best, towards)) + CLEARLY) best = way;
  }
  if (best) return dot(best, towards) < -CLEARLY ? (best.map((c) => 0 - c) as Vec3) : best;
  // A slanted axis: the way to the viewer, square to it, or to the front where the viewer looks along it.
  for (const way of [towards, [0, -1, 0], [1, 0, 0]] as Vec3[]) {
    const along = dot(way, axis);
    const square = way.map((c, i) => c - along * axis[i]!) as Vec3;
    if (Math.hypot(...square) > 0.05) return square;
  }
  return [0, 0, 1];
}
