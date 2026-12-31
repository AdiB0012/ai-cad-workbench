// The section view (F-109, docs/architecture.md, "Section view"): where the
// plane stands, which side of it is hidden, and the slider that moves it. All
// of it is a view setting of the window (AD-01).
import { Plane, Vector3 } from 'three';
import type { Vec3 } from '../core';

export type Axis = 'x' | 'y' | 'z';

export const AXES: Axis[] = ['x', 'y', 'z'];

const WAYS: Record<Axis, Vec3> = { x: [1, 0, 0], y: [0, 1, 0], z: [0, 0, 1] };

/** A cut across what the view shows. */
export interface Section {
  /** The plane's normal, of length 1: an axis of the model, or the way of a face the plane was set to. */
  way: Vec3;
  /** Where the plane stands along it, in mm from the origin. */
  at: number;
  /** Which side of the plane is hidden: past it along `way`, or before it. */
  hidden: 'past' | 'before';
}

/**
 * How far past the plane the model is still drawn, in mm. A face that lies
 * on the plane, as after a click on it, is then kept whole and shows in its
 * own colour: without this it would fight with the cut for each pixel.
 */
export const KEPT_MM = 0.002;

/** How near a normal must be to an axis to count as that axis: the cosine of a thousandth of a degree. */
const ALONG_AXIS = 1 - 1.5e-10;

const dot = (a: Vec3, b: Vec3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];

/** The normal of a cut across `axis`. */
export function wayOf(axis: Axis): Vec3 {
  return WAYS[axis];
}

/** The axis the plane of `section` stands across, or `null` for a slanted one. */
export function axisOf({ way }: Pick<Section, 'way'>): Axis | null {
  return AXES.find((axis) => dot(way, WAYS[axis]) >= ALONG_AXIS) ?? null;
}

/**
 * The plane through `point` across `normal`, with what lies along `normal`
 * hidden. One across an axis of the model runs the axis's way, so the slider
 * and its number read as for any other cut there.
 */
export function sectionAt(point: Vec3, normal: Vec3): Section {
  const length = Math.hypot(...normal);
  const unit = normal.map((c) => c / length) as Vec3;
  for (const axis of AXES) {
    const along = dot(unit, WAYS[axis]);
    if (Math.abs(along) >= ALONG_AXIS) return { way: WAYS[axis], at: dot(point, WAYS[axis]), hidden: along > 0 ? 'past' : 'before' };
  }
  return { way: unit, at: dot(point, unit), hidden: 'past' };
}

/** The way from the plane into what it hides, of length 1. */
export function intoHidden({ way, hidden }: Section): Vec3 {
  return hidden === 'past' ? way : (way.map((c) => 0 - c) as Vec3);
}

/** Whether `section` hides the point. */
export function hides({ way, at, hidden }: Section, { x, y, z }: { x: number; y: number; z: number }): boolean {
  const past = dot(way, [x, y, z]) - at;
  return (hidden === 'past' ? past : -past) > KEPT_MM;
}

/** The plane as Three.js takes it: it hides what lies on the plane's negative side. */
export function clipPlane(section: Section): Plane {
  const into = intoHidden(section);
  return new Plane(new Vector3(...into).negate(), (section.hidden === 'past' ? section.at : -section.at) + KEPT_MM);
}

/** The side to hide so that a viewer in the direction `towards` from the model looks into the cut. Edge-on, it is the far side of `way`. */
export function sideTowards(way: Vec3, towards: Vec3): Section['hidden'] {
  return dot(way, towards) < -1e-6 ? 'before' : 'past';
}

/** The same cut with its other side hidden. */
export function flipped(section: Section): Section {
  return { ...section, hidden: section.hidden === 'past' ? 'before' : 'past' };
}

/** A slider step of 1, 2 or 5 times a power of ten, about a 500th of `span`, at least 0.01 mm. */
export function stepFor(span: number): number {
  const rough = Math.max(span / 500, 0.01);
  const power = 10 ** Math.floor(Math.log10(rough));
  const step = [1, 2, 5, 10].map((m) => m * power).find((s) => s >= rough) ?? rough;
  return Number(step.toPrecision(1));
}

/**
 * `at` as the slider can hold it: on a step from `low`, inside `low` to
 * `high`. The browser snaps the slider the same way, so the cut, its label
 * and the slider agree. A `high` that is no whole number of steps from
 * `low` is out of reach; the cut there would hide nothing.
 */
export function snapped(at: number, [low, high]: [number, number]): number {
  const step = stepFor(high - low);
  const steps = Math.floor((high - low) / step + 1e-9);
  const n = Math.min(Math.max(Math.round((at - low) / step), 0), steps);
  return Number((low + n * step).toFixed(6));
}

/** Where along `span` a cut at `at` lies, from 0 to 1. */
export function share(at: number, [low, high]: [number, number]): number {
  return high > low ? Math.min(Math.max((at - low) / (high - low), 0), 1) : 0.5;
}

/** The cut at `share` of `span`, on the slider's steps. */
export function at(part: number, span: [number, number]): number {
  return snapped(span[0] + part * (span[1] - span[0]), span);
}

/**
 * Where a cut that stood at `at` stands once the model runs over `span`: it
 * stays at its very place, as one set to a face does, unless that lies
 * outside. Then it goes to the nearest step inside.
 */
export function kept(at: number, span: [number, number]): number {
  return at >= span[0] && at <= span[1] ? at : snapped(at, span);
}

/** Where a plane stands in mm, as its panel and its handle say it. A face at 0 comes out of the mesh a hair below, and no size reads "-0.00". */
export function placeText(at: number): string {
  return (Math.abs(at) < 0.005 ? 0 : at).toFixed(2);
}
