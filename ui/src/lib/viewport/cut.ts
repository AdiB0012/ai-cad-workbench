// The faces the section view cuts (F-109, docs/architecture.md, "Section
// view"). Where the plane goes through material the cut is filled, with fine
// lines across it, in the colour of its part or of its kind of bought part,
// and its outline is drawn around it. So a wall, the insert in it and the air
// below the insert read as three things.
//
// The fill needs no geometry of its own. Seen through a pixel, the plane is
// inside a closed body when the way behind it leaves the body once more than
// it enters: the stencil buffer counts that, and the fill is drawn where the
// count is not zero. An imported surface that does not close has no such count
// and gets no fill. So the fill costs the same for any shape, and moving the
// plane moves a uniform. Only the outline is worked out from the mesh. The
// layer lives apart from the scene so that it can be tested without WebGL.
import {
  AlwaysStencilFunc,
  BackSide,
  Box3,
  BufferAttribute,
  BufferGeometry,
  Color,
  DecrementWrapStencilOp,
  DoubleSide,
  FrontSide,
  Group,
  IncrementWrapStencilOp,
  LineBasicMaterial,
  LineSegments,
  Matrix4,
  Mesh,
  MeshBasicMaterial,
  NotEqualStencilFunc,
  type Plane,
  PlaneGeometry,
  ShaderMaterial,
  Vector2,
  Vector3,
  ZeroStencilOp,
} from 'three';
import { LineMaterial } from 'three/addons/lines/LineMaterial.js';
import { LineSegments2 } from 'three/addons/lines/LineSegments2.js';
import { LineSegmentsGeometry } from 'three/addons/lines/LineSegmentsGeometry.js';
import type { BoughtItem, Vec3 } from '../core';
import type { Cover } from './cover';
import type { ParsedMesh } from './mesh';
import { intoHidden, KEPT_MM, type Section } from './section';
import { type CutLine, insideSlice, lineOn, onPlane, type Slice, sliceOf } from './slice';

/** How many colours the parts take turns with. */
export const PART_COLORS = 8;

/** What stands in a part. A part of the project the user buys goes in the colour of a component (F-404). */
type PlacedKind = Exclude<BoughtItem['kind'], 'part'>;

/** A part's colour by its number, the colour of a kind of bought part, or none, as on the overhang map. */
export type CutColor = number | PlacedKind | 'plain';

/** The kinds of bought parts, each with a colour of its own. */
export const BOUGHT_KINDS: PlacedKind[] = ['screw', 'nut', 'heat_insert', 'bearing', 'shaft', 'gear', 'component'];

/** How a cut is filled. */
export interface CutPaint {
  color: CutColor;
  /** The way of the lines across it, as an index into {@link HATCHES}. */
  hatch: number;
  /** The surface does not close, as in some imported files: the cut has its lines and no inside (F-704). */
  open?: true;
}

/**
 * The ways of the lines, in degrees from level: 45 first, the other
 * direction for the next part, then other angles, as ISO 128-3 has it for
 * parts that touch.
 */
export const HATCHES = [45, 135, 60, 120, 30, 150, 75, 105];

/** The fill of the project's part number `index`. A part that gets a colour again gets other lines with it. */
export function partPaint(index: number): CutPaint {
  return { color: index % PART_COLORS, hatch: (index + Math.floor(index / PART_COLORS)) % HATCHES.length };
}

/** The fill of a bought part. */
export function boughtPaint(kind: BoughtItem['kind']): CutPaint {
  const color = kind === 'part' ? 'component' : kind;
  return { color, hatch: BOUGHT_KINDS.indexOf(color) % 2 === 0 ? 1 : 0 };
}

/** The colours of the cut, from the theme. */
export interface CutColors {
  parts: string[];
  bought: Record<PlacedKind, string>;
  plain: string;
  /** The ghost of a waiting change (F-205). */
  ghost: string;
  /** The lines across a cut and around it. */
  line: string;
  /** The frame around the plane. */
  frame: string;
}

/** One body the plane may go through. */
export interface CutBody {
  key: string;
  mesh: ParsedMesh;
  /** The body's mesh as the scene draws it: the fill counts its faces. */
  geometry: BufferGeometry;
  /** Where it stands. */
  matrix: Matrix4;
  cover: () => Cover;
  paint: CutPaint;
  /** How solid the fill is, from 0 to 1. */
  opacity: number;
  ghost: boolean;
}

/** After the model's faces and lines, before the ghost. Each body's passes follow each other: the fill of the next one counts anew. */
const ORDER = 0.1;
const GHOST_ORDER = 2.1;
const STEP = 0.0001;

/** The least gap between two lines across a cut and how thick the outline is, in CSS pixels. */
const GAP_PX = 8;
const OUTLINE_PX = 1.75;
/** How strong the lines across a cut are beside those around it. */
const HATCH_STRENGTH = 0.5;

/** How far the frame around the plane stands off the model, as a share of its size, and at least, in mm. */
const FRAME_ROOM = 0.06;
const FRAME_LEAST_MM = 2;

const VERTEX = /* glsl */ `
  uniform vec3 uRight;
  uniform vec3 uUp;
  varying vec2 vPlane;
  void main() {
    vec4 at = modelMatrix * vec4(position, 1.0);
    vPlane = vec2(dot(at.xyz, uRight), dot(at.xyz, uUp));
    gl_Position = projectionMatrix * viewMatrix * at;
  }
`;

// The lines keep about the same gap on the screen at any zoom: between two
// steps of the zoom every second line fades. They stay where they are on the
// part, so they do not swim while the view turns.
const FRAGMENT = /* glsl */ `
  uniform vec3 uColor;
  uniform vec3 uLine;
  uniform vec2 uAcross;
  uniform float uOpacity;
  uniform float uRatio;
  varying vec2 vPlane;
  float strokes(float at, float gap, float pixel) {
    float off = abs(fract(at / gap - 0.5) - 0.5) * gap / pixel;
    return 1.0 - smoothstep(0.3, 1.1, off);
  }
  void main() {
    float at = dot(vPlane, uAcross);
    float pixel = max(length(vec2(dFdx(at), dFdy(at))) * uRatio, 1e-6);
    float level = log2(pixel * ${GAP_PX.toFixed(1)});
    float gap = exp2(floor(level) + 1.0);
    float line = max(strokes(at, gap, pixel), strokes(at, 0.5 * gap, pixel) * (1.0 - fract(level)));
    gl_FragColor = vec4(mix(uColor, uLine, ${HATCH_STRENGTH.toFixed(2)} * line), uOpacity);
    #include <colorspace_fragment>
  }
`;

/** What the layer keeps of one body. */
interface Drawn {
  body: CutBody;
  slice: Slice;
  /** What the slice was cut with: the plane and where the body stands. */
  stamp: string;
  /** Count the body's back faces up and its front faces down. */
  counting: [Mesh, Mesh];
  fill: Mesh<PlaneGeometry, ShaderMaterial>;
  outline: LineSegments2 | null;
}

export class CutLayer {
  /** What the scene draws. */
  readonly group = new Group();
  private readonly drawn = new Map<string, Drawn>();
  private section: Section | null = null;
  private colors: CutColors = {
    parts: Array.from({ length: PART_COLORS }, () => '#12A594'),
    bought: { screw: '#5B6472', nut: '#98A0AD', heat_insert: '#C9A227', bearing: '#4F7396', shaft: '#737C8A', gear: '#8C6F4E', component: '#8A8378' },
    plain: '#9AA0AC',
    ghost: '#2563EB',
    line: '#2A2C33',
    frame: '#2563EB',
  };
  /** One sheet for every fill: the same corners give each pixel the same depth, so a later fill lies over an earlier one. */
  private readonly sheet = new PlaneGeometry(1, 1);
  private readonly fills = new Map<string, ShaderMaterial>();
  private readonly shared = { uRight: { value: new Vector3() }, uUp: { value: new Vector3() }, uRatio: { value: 1 } };
  private readonly up: MeshBasicMaterial;
  private readonly down: MeshBasicMaterial;
  private readonly outlines = new LineMaterial({
    linewidth: OUTLINE_PX,
    transparent: true,
    depthWrite: false,
    polygonOffset: true,
    polygonOffsetFactor: -1,
    polygonOffsetUnits: -1,
  });
  private readonly dimOutlines = this.outlines.clone();
  private readonly frameLines = new LineBasicMaterial({ transparent: true, opacity: 0.65, depthWrite: false });
  private readonly frame = new LineSegments(new BufferGeometry(), this.frameLines);
  private corners: Vec3[] | null = null;

  /** `plane` is the scene's clipping plane, which it moves with the section. */
  constructor(plane: Plane) {
    this.group.name = 'cut';
    const counting = { colorWrite: false, depthWrite: false, depthTest: false, transparent: true, stencilWrite: true, stencilFunc: AlwaysStencilFunc, clippingPlanes: [plane] };
    this.up = new MeshBasicMaterial({ ...counting, side: BackSide, stencilZPass: IncrementWrapStencilOp });
    this.down = new MeshBasicMaterial({ ...counting, side: FrontSide, stencilZPass: DecrementWrapStencilOp });
    this.dimOutlines.opacity = 0.5;
    this.frame.visible = false;
    this.frame.renderOrder = ORDER;
    this.frame.frustumCulled = false;
    this.group.add(this.frame);
  }

  /**
   * Cuts `bodies` with `section`, or shows no cut with `null`. A body listed
   * later lies over an earlier one where both fill the plane, as a screw's
   * thread does in its hole. `box` holds all the plane may go through.
   */
  set(section: Section | null, bodies: CutBody[], box: Box3): void {
    this.section = section;
    const now = new Map(section ? bodies.map((body) => [body.key, body] as const) : []);
    for (const [key, drawn] of this.drawn) {
      if (now.get(key)?.geometry !== drawn.body.geometry) this.drop(key, drawn);
    }
    this.place(section, box);
    if (!section) return;
    const stamp = `${section.way.join()} ${section.hidden} ${section.at}`;
    const [model, ghost] = [bodies.filter((b) => !b.ghost), bodies.filter((b) => b.ghost)];
    for (const [list, first] of [[model, ORDER], [ghost, GHOST_ORDER]] as const) {
      list.forEach((body, i) => this.cut(body, stamp, first + (4 * i + 1) * STEP));
    }
  }

  /** The bodies the plane goes through, in the order of {@link set}, without the ghost's. */
  get cutting(): string[] {
    return this.through().filter(({ body }) => !body.ghost).map(({ body }) => body.key);
  }

  /** The corners of the frame around the plane, in turn, or `null` without a cut. */
  get around(): Vec3[] | null {
    return this.corners;
  }

  /**
   * The body of the model whose material the plane goes through at `point`,
   * the uppermost where two do, or `null` in the air. The ghost lies over
   * the part it changes and is none, nor is one that `besides` answers true
   * for.
   */
  bodyAt(point: Vector3, besides: (key: string) => boolean = () => false): string | null {
    const section = this.section;
    if (!section) return null;
    const found = this.through()
      .reverse()
      .find(({ body, slice }) => {
        if (body.ghost || body.paint.open || besides(body.key)) return false;
        const local = point.clone().applyMatrix4(body.matrix.clone().invert());
        return insideSlice(slice, inBody(section, body.matrix).normal, local.toArray());
      });
    return found?.body.key ?? null;
  }

  /** Calls `visit` with both ends of each line around the cut of a body of the model, where they stand, and with the line's face. */
  lines(visit: (key: string, face: number, from: Vector3, to: Vector3) => void): void {
    const [from, to] = [new Vector3(), new Vector3()];
    for (const { body, slice } of this.through()) {
      if (body.ghost) continue;
      for (let i = 0; i < slice.faces.length; i += 1) {
        visit(
          body.key,
          slice.faces[i]!,
          from.fromArray(slice.points, 6 * i).applyMatrix4(body.matrix),
          to.fromArray(slice.points, 6 * i + 3).applyMatrix4(body.matrix),
        );
      }
    }
  }

  /** The line around the cut of the body `key` that lies on `face`, the one nearest to `point`, where the body stands; its pieces are in the body's own coordinates. */
  lineOn(key: string, face: number, point: Vec3): CutLine | null {
    const drawn = this.through().find(({ body }) => body.key === key && !body.ghost);
    if (!drawn) return null;
    const { matrix } = drawn.body;
    const line = lineOn(drawn.slice, face, new Vector3(...point).applyMatrix4(matrix.clone().invert()).toArray());
    return line && { ...line, at: new Vector3(...line.at).applyMatrix4(matrix).toArray() };
  }

  setColors(colors: CutColors): void {
    this.colors = colors;
    this.outlines.color.set(colors.line);
    this.dimOutlines.color.set(colors.line);
    this.frameLines.color.set(colors.frame);
    for (const [name, material] of this.fills) this.color(material, name);
  }

  /** `ratio` is how many pixels of the screen one CSS pixel takes. */
  setRatio(ratio: number): void {
    this.shared.uRatio.value = ratio;
  }

  dispose(): void {
    this.set(null, [], new Box3());
    for (const material of [...this.fills.values(), this.up, this.down, this.outlines, this.dimOutlines, this.frameLines]) material.dispose();
    this.fills.clear();
    this.sheet.dispose();
    this.frame.geometry.dispose();
  }

  /** The bodies the plane goes through. */
  private through(): Drawn[] {
    return [...this.drawn.values()].filter(({ slice }) => slice.faces.length > 0).sort((a, b) => a.fill.renderOrder - b.fill.renderOrder);
  }

  private cut(body: CutBody, plane: string, order: number): void {
    const stamp = `${plane} ${body.matrix.elements.join()}`;
    let drawn = this.drawn.get(body.key);
    if (!drawn) {
      const counting: [Mesh, Mesh] = [new Mesh(body.geometry, this.up), new Mesh(body.geometry, this.down)];
      const fill = new Mesh(this.sheet, this.fill(body));
      for (const object of [...counting, fill]) object.matrixAutoUpdate = false;
      // Wherever the camera is, the sheet is cut to what the stencil says.
      fill.frustumCulled = false;
      this.group.add(...counting, fill);
      drawn = { body, slice: { points: new Float32Array(), faces: new Uint32Array() }, stamp: '', counting, fill, outline: null };
      this.drawn.set(body.key, drawn);
    }
    drawn.body = body;
    if (drawn.stamp !== stamp) {
      drawn.stamp = stamp;
      const { normal, at } = inBody(this.section!, body.matrix);
      drawn.slice = sliceOf(body.mesh, body.cover(), normal, at);
      this.draw(drawn);
    }
    const { counting, fill, outline, slice } = drawn;
    fill.material = this.fill(body);
    fill.matrix.copy(this.standing);
    fill.matrixWorld.copy(this.standing);
    for (const mesh of counting) {
      mesh.matrix.copy(body.matrix);
      mesh.matrixWorld.copy(body.matrix);
      mesh.renderOrder = order;
    }
    fill.renderOrder = order + STEP;
    if (outline) {
      outline.renderOrder = order + 2 * STEP;
      outline.material = body.opacity < 1 ? this.dimOutlines : this.outlines;
    }
    for (const object of [...counting, fill]) object.visible = slice.faces.length > 0 && !body.paint.open;
  }

  /** Where the sheet of every fill stands: over the whole model, on the plane. */
  private readonly standing = new Matrix4();

  /** Draws the outline anew. Its buffers have the size of the cut, which changes as the plane moves. */
  private draw(drawn: Drawn): void {
    this.dropOutline(drawn);
    if (drawn.slice.faces.length === 0) return;
    const geometry = new LineSegmentsGeometry().setPositions(drawn.slice.points);
    const outline = new LineSegments2(geometry, this.outlines);
    outline.matrixAutoUpdate = false;
    outline.matrix.copy(drawn.body.matrix);
    outline.matrixWorld.copy(drawn.body.matrix);
    outline.frustumCulled = false;
    drawn.outline = outline;
    this.group.add(outline);
  }

  private drop(key: string, drawn: Drawn): void {
    this.group.remove(...drawn.counting, drawn.fill);
    this.dropOutline(drawn);
    this.drawn.delete(key);
  }

  private dropOutline(drawn: Drawn): void {
    if (!drawn.outline) return;
    this.group.remove(drawn.outline);
    drawn.outline.geometry.dispose();
    drawn.outline = null;
  }

  /** Stands the sheet and the frame on the plane, over all of `box`. */
  private place(section: Section | null, box: Box3): void {
    this.frame.visible = section !== null && !box.isEmpty();
    this.corners = null;
    if (!section || box.isEmpty()) return;
    // As the viewer sees them, who looks at the plane from the side it hides: the lines then run as beside their name in the panel.
    const [right, up] = onPlane(intoHidden(section));
    const normal = new Vector3(...section.way);
    this.shared.uRight.value.set(...right);
    this.shared.uUp.value.set(...up);
    // As far past the plane as the model is drawn.
    const at = section.at + (section.hidden === 'past' ? KEPT_MM : -KEPT_MM);
    const [r, u] = [new Vector3(...right), new Vector3(...up)];
    const middle = box.getCenter(new Vector3());
    const reach = 2 * box.getSize(new Vector3()).length();
    middle.addScaledVector(normal, at - middle.dot(normal));
    this.standing.makeBasis(r.clone().multiplyScalar(reach), u.clone().multiplyScalar(reach), normal).setPosition(middle);

    const [across, along] = [spanOf(box, right), spanOf(box, up)];
    const room = Math.max(FRAME_ROOM * Math.hypot(across[1] - across[0], along[1] - along[0]), FRAME_LEAST_MM);
    this.corners = [
      [across[0] - room, along[0] - room],
      [across[1] + room, along[0] - room],
      [across[1] + room, along[1] + room],
      [across[0] - room, along[1] + room],
    ].map(([x, y]) => r.clone().multiplyScalar(x!).addScaledVector(u, y!).addScaledVector(normal, at).toArray());
    const sides = this.corners.flatMap((corner, i) => [...corner, ...this.corners![(i + 1) % 4]!]);
    const lines = this.frame.geometry.getAttribute('position');
    if (lines) {
      (lines.array as Float32Array).set(sides);
      lines.needsUpdate = true;
    } else {
      this.frame.geometry.setAttribute('position', new BufferAttribute(Float32Array.from(sides), 3));
    }
  }

  /** The material of a body's fill. Bodies that look the same share it. */
  private fill({ paint, opacity, ghost }: CutBody): ShaderMaterial {
    const color = ghost ? 'ghost' : paint.color;
    const name = `${color} ${paint.hatch} ${opacity}`;
    let material = this.fills.get(name);
    if (!material) {
      const angle = (HATCHES[paint.hatch % HATCHES.length]! * Math.PI) / 180;
      material = new ShaderMaterial({
        vertexShader: VERTEX,
        fragmentShader: FRAGMENT,
        side: DoubleSide,
        transparent: true,
        depthWrite: opacity === 1,
        // Before a face pushed back that lies on the plane, and behind the outline.
        polygonOffset: true,
        polygonOffsetFactor: 0.5,
        polygonOffsetUnits: 0.5,
        stencilWrite: true,
        stencilFunc: NotEqualStencilFunc,
        stencilRef: 0,
        // The next body counts from zero.
        stencilZFail: ZeroStencilOp,
        stencilZPass: ZeroStencilOp,
        uniforms: {
          ...this.shared,
          uColor: { value: new Color() },
          uLine: { value: new Color() },
          uOpacity: { value: opacity },
          // Square to the lines.
          uAcross: { value: new Vector2(-Math.sin(angle), Math.cos(angle)) },
        },
      });
      this.color(material, name);
      this.fills.set(name, material);
    }
    return material;
  }

  private color(material: ShaderMaterial, name: string): void {
    const key = name.split(' ')[0]!;
    const { parts, bought, plain, ghost, line } = this.colors;
    const color = key === 'ghost' ? ghost : key === 'plain' ? plain : (bought[key as PlacedKind] ?? parts[Number(key) % parts.length] ?? plain);
    (material.uniforms.uColor!.value as Color).set(color);
    (material.uniforms.uLine!.value as Color).set(line);
  }
}

/** The section's plane in the coordinates of a body that stands at `matrix`, as far past it as the body is drawn. */
function inBody(section: Section, matrix: Matrix4): { normal: Vec3; at: number } {
  const into = new Vector3(...intoHidden(section));
  const at = (section.hidden === 'past' ? section.at : -section.at) + KEPT_MM;
  const moved = new Vector3().setFromMatrixPosition(matrix);
  const normal = into.clone().applyMatrix4(matrix.clone().setPosition(0, 0, 0).transpose());
  return { normal: normal.toArray(), at: at - into.dot(moved) };
}

/** From where to where `box` reaches along `way`. */
export function spanOf(box: Box3, way: Vec3): [number, number] {
  let [low, high] = [0, 0];
  (['x', 'y', 'z'] as const).forEach((axis, i) => {
    const [a, b] = [way[i]! * box.min[axis], way[i]! * box.max[axis]];
    low += Math.min(a, b);
    high += Math.max(a, b);
  });
  return [low, high];
}
