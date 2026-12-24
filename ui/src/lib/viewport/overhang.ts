// The overhang map (F-600, docs/architecture.md, "Viewport"): the model's
// faces in steps of colour by how far they lean out over nothing, as each
// part prints. The core says how a part lies on its plate and which overhang
// prints without support; the graphics card reads the angle off the exact
// normals the worker gave the mesh, so the colours change where the surface
// does and not where a triangle ends.
import { Color, type Plane, ShaderMaterial, Vector4 } from 'three';
import type { Pose } from '../core';

/** The steps of the map: three up to the limit, and three past it. */
const STEPS = 3;

/** How many colours the map has: one for what does not lean out, and one for each step. */
export const MAP_COLORS = 1 + 2 * STEPS;

/** An angle this little past the end of a step still belongs to it, in degrees: a chamfer of 45° is one, whatever the last digit says. */
const SLACK_DEG = 0.05;

/** A face that looks straight down lies on the plate when it is no higher over it than this, in mm. */
const ON_PLATE_MM = 0.01;

/**
 * Where each step of the map begins, in degrees from the vertical, and where
 * the last one ends: 0 is a wall, `limit` the steepest overhang that prints
 * without support, and 90 a ceiling. A limit of 45 gives 0, 15, 30, 45, 60,
 * 75 and 90.
 */
export function mapSteps(limit: number): number[] {
  const steps: number[] = [];
  for (let i = 0; i < STEPS; i += 1) steps.push((limit * i) / STEPS);
  for (let i = 0; i <= STEPS; i += 1) steps.push(limit + ((90 - limit) * i) / STEPS);
  return steps;
}

/** The colour of the map for a surface that leans out by `angle` degrees: 0 for none, then one for each step. */
export function mapColorAt(angle: number, limit: number): number {
  return mapSteps(limit)
    .slice(0, -1)
    .filter((from) => angle > from + SLACK_DEG).length;
}

/** The way a part prints, in the part's own coordinates. */
export interface PrintWay {
  /** The direction that points up from the plate, of length 1. */
  up: [number, number, number];
  /** How high the part's origin lies over the plate, in mm. */
  height: number;
}

/** The way a part prints that lies on its plate at `pose`. */
export function printWay({ rotation, move_mm }: Pose): PrintWay {
  return { up: rotation[2], height: move_mm[2] };
}

/** How the whole view draws its faces now: see-through or not. */
export interface MapLook {
  transparent: boolean;
  opacity: number;
  depthWrite: boolean;
}

const VERTEX = /* glsl */ `
  uniform vec4 uWay;
  varying vec3 vOwn;
  varying vec3 vSeen;
  varying float vHeight;
  #include <clipping_planes_pars_vertex>
  void main() {
    vOwn = normal;
    vSeen = normalMatrix * normal;
    vHeight = dot(uWay.xyz, position) + uWay.w;
    #include <begin_vertex>
    #include <project_vertex>
    #include <clipping_planes_vertex>
  }
`;

const FRAGMENT = /* glsl */ `
  uniform vec4 uWay;
  uniform vec3 uColors[${MAP_COLORS}];
  uniform float uSteps[${MAP_COLORS - 1}];
  uniform float uOpacity;
  varying vec3 vOwn;
  varying vec3 vSeen;
  varying float vHeight;
  #include <clipping_planes_pars_fragment>
  void main() {
    #include <clipping_planes_fragment>
    float down = clamp(-dot(normalize(vOwn), uWay.xyz), -1.0, 1.0);
    float angle = degrees(asin(down));
    vec3 color = uColors[0];
    bool onPlate = down > 0.9999 && vHeight < ${ON_PLATE_MM.toFixed(3)};
    if (!onPlate) {
      for (int i = 0; i < ${MAP_COLORS - 1}; i += 1) {
        if (angle > uSteps[i] + ${SLACK_DEG.toFixed(3)}) color = uColors[i + 1];
      }
    }
    // A little shade tells one face from the next. It stays small, so each colour is still the legend's.
    float facing = abs(normalize(vSeen).z);
    gl_FragColor = vec4(color * mix(0.78, 1.0, facing), uOpacity);
    #include <colorspace_fragment>
  }
`;

/** The materials of the map: one for each way to print there is in the scene, solid and faint. */
export class OverhangMap {
  private readonly materials = new Map<string, ShaderMaterial>();
  private readonly ways = new Map<string, PrintWay | null>();
  private colors: Color[] = Array.from({ length: MAP_COLORS }, () => new Color());
  private limit = 45;
  private planes: Plane[] | null = null;
  private look: (waiting: boolean) => MapLook = () => ({ transparent: false, opacity: 1, depthWrite: true });
  private on = false;

  /** Whether the map shows. */
  get shown(): boolean {
    return this.on;
  }

  /**
   * Shows the map with its limit at `limit` degrees. `ways` says how each
   * body prints, by its key in the scene, or `null` where nobody knows yet.
   * With `null` in place of all of them the map is off.
   */
  set(limit: number, ways: ReadonlyMap<string, PrintWay | null> | null): void {
    this.on = ways !== null;
    this.limit = limit;
    this.ways.clear();
    for (const [key, way] of ways ?? []) this.ways.set(key, way);
    // What no body needs any more goes; the rest is told the limit.
    const used = new Set([...this.ways.values()].flatMap((way) => (way ? [nameOf(way, false), nameOf(way, true)] : [])));
    for (const [name, material] of this.materials) {
      if (used.has(name)) continue;
      material.dispose();
      this.materials.delete(name);
    }
    for (const material of this.materials.values()) material.uniforms.uSteps!.value = this.steps();
  }

  /** The map's material for the body `key`, or `null` when nobody knows how it prints. */
  material(key: string, waiting: boolean): ShaderMaterial | null {
    const way = this.ways.get(key);
    if (!this.on || !way) return null;
    const name = nameOf(way, waiting);
    let material = this.materials.get(name);
    if (!material) {
      material = new ShaderMaterial({
        vertexShader: VERTEX,
        fragmentShader: FRAGMENT,
        clipping: true,
        // Pushed back like the plain faces, so the edges win the depth test.
        polygonOffset: true,
        polygonOffsetFactor: 1,
        polygonOffsetUnits: 1,
        uniforms: {
          uWay: { value: new Vector4(...way.up, way.height) },
          uColors: { value: this.colors },
          uSteps: { value: this.steps() },
          uOpacity: { value: 1 },
        },
      });
      material.userData.waiting = waiting;
      this.dress(material);
      this.materials.set(name, material);
    }
    return material;
  }

  /** The map's colours: first that of what does not lean out, then one for each step. */
  setColors(colors: readonly string[]): void {
    this.colors = colors.map((color) => new Color(color));
    for (const material of this.materials.values()) material.uniforms.uColors!.value = this.colors;
  }

  /** Cuts the map as the section view does, and draws it see-through as the rest of the view. */
  setLook(planes: Plane[] | null, look: (waiting: boolean) => MapLook): void {
    this.planes = planes;
    this.look = look;
    for (const material of this.materials.values()) this.dress(material);
  }

  dispose(): void {
    this.set(this.limit, null);
  }

  /** How many materials it holds, for tests. */
  get size(): number {
    return this.materials.size;
  }

  private steps(): number[] {
    return mapSteps(this.limit).slice(0, -1);
  }

  private dress(material: ShaderMaterial): void {
    const { transparent, opacity, depthWrite } = this.look(material.userData.waiting === true);
    Object.assign(material, { transparent, depthWrite, clippingPlanes: this.planes, needsUpdate: true });
    material.uniforms.uOpacity!.value = opacity;
  }
}

function nameOf({ up, height }: PrintWay, waiting: boolean): string {
  return `${up.join()} ${height} ${waiting}`;
}
