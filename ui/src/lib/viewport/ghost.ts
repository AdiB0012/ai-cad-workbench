// The ghost of a change that waits for the user's decision (F-205,
// docs/architecture.md, "Viewport"): the staged meshes, see-through in the
// accent colour over the saved model, with dashed edges. It cannot be
// picked. It lives apart from the scene so that it can be tested without
// WebGL.
import {
  Box3,
  BufferAttribute,
  BufferGeometry,
  Group,
  LineDashedMaterial,
  LineSegments,
  Mesh,
  MeshStandardMaterial,
  type Plane,
  Vector3,
} from 'three';
import { edgeLines, LIGHTER_SHARE, type ParsedMesh, type SmoothLines } from './mesh';
import { stand } from './pose';
import type { SceneBody } from './scene';

/** How see-through the ghost is. */
const OPACITY = 0.35;

/** How see-through a ghost part is while it waits for a rebuild: its mesh may be out of date. */
const WAITING_OPACITY = 0.12;

/** How see-through the edges of a waiting part are. */
const WAITING_EDGE_OPACITY = 0.35;

/** A dash's length as a share of the ghost's size, so the dashes look the same at any size in mm. */
const DASH = 1 / 60;

/** The shortest dash, in mm. */
const MIN_DASH = 0.05;

/** What the layer keeps of one body. */
interface Body {
  group: Group;
  mesh: Mesh;
  sharp: LineSegments;
  /** The borders between smoothly joined faces (F-109). */
  smooth: LineSegments;
  parsed: ParsedMesh;
  waiting: boolean;
}

function faces(opacity: number): MeshStandardMaterial {
  return new MeshStandardMaterial({
    roughness: 0.6,
    metalness: 0.05,
    transparent: true,
    opacity,
    depthWrite: false,
    // Where the ghost lies on a face of the model, the ghost shows, also
    // over the colour of a picked face, which lies between the two.
    polygonOffset: true,
    polygonOffsetFactor: -3,
    polygonOffsetUnits: -3,
  });
}

/**
 * The ghost's edges count as see-through also at full strength: those are
 * drawn after everything else, so no see-through part in front dims them.
 */
function dashed(opacity: number): LineDashedMaterial {
  return new LineDashedMaterial({ dashSize: 1, gapSize: 0.6, transparent: true, opacity });
}

export class GhostLayer {
  /** What the scene draws: one group per body. */
  readonly group = new Group();
  private readonly bodies = new Map<string, Body>();
  /** The keys of the bodies whose part the user hid (F-109). */
  private hidden = new Set<string>();
  private readonly faces = faces(OPACITY);
  private readonly waitingFaces = faces(WAITING_OPACITY);
  private readonly edges = dashed(1);
  private readonly waitingEdges = dashed(WAITING_EDGE_OPACITY);
  /** The lines between smoothly joined faces while they are lighter than sharp edges. */
  private readonly lighterEdges = dashed(LIGHTER_SHARE);
  private readonly waitingLighterEdges = dashed(WAITING_EDGE_OPACITY * LIGHTER_SHARE);
  private smoothLines: SmoothLines = 'lighter';

  constructor() {
    this.group.name = 'ghost';
  }

  /**
   * Draws `bodies`, and nothing else; an empty list takes the ghost away.
   * A body drawn before keeps its geometry. One whose part waits for a
   * rebuild draws fainter.
   */
  set(bodies: SceneBody[]): void {
    const listed = new Set(bodies.map((b) => b.key));
    for (const [key, body] of this.bodies) {
      if (!listed.has(key)) {
        this.group.remove(body.group);
        body.mesh.geometry.dispose();
        body.sharp.geometry.dispose();
        body.smooth.geometry.dispose();
        this.bodies.delete(key);
      }
    }
    for (const { key, pose, mesh: parsed, waiting } of bodies) {
      let body = this.bodies.get(key);
      if (!body) {
        const geometry = new BufferGeometry();
        geometry.setAttribute('position', new BufferAttribute(parsed.positions, 3));
        geometry.setAttribute('normal', new BufferAttribute(parsed.normals, 3));
        geometry.setIndex(new BufferAttribute(parsed.triangles, 1));
        geometry.computeBoundingSphere();
        const mesh = new Mesh(geometry, this.faces);
        const edges = (smooth: boolean): LineSegments => {
          const lines = new BufferGeometry();
          lines.setAttribute('position', new BufferAttribute(edgeLines(parsed, smooth).points, 3));
          return new LineSegments(lines, this.edges).computeLineDistances();
        };
        const [sharp, smooth] = [edges(false), edges(true)];
        // After the model, so the ghost lies over it.
        mesh.renderOrder = 1;
        sharp.renderOrder = 2;
        smooth.renderOrder = 2;
        const group = new Group();
        group.name = `ghost:${key}`;
        group.add(mesh, sharp, smooth);
        body = { group, mesh, sharp, smooth, parsed, waiting };
        this.bodies.set(key, body);
        this.group.add(group);
      }
      stand(body.group, pose);
      body.waiting = waiting;
      body.group.visible = !this.hidden.has(key);
      this.dress(body);
    }
    this.dashes();
  }

  /** Draws the lines between smoothly joined faces like the ghost's sharp edges, fainter, or not at all (F-109). */
  setSmoothLines(how: SmoothLines): void {
    this.smoothLines = how;
    for (const body of this.bodies.values()) {
      this.dress(body);
    }
  }

  /** Gives a body the materials of its state. */
  private dress(body: Body): void {
    body.mesh.material = body.waiting ? this.waitingFaces : this.faces;
    body.sharp.material = body.waiting ? this.waitingEdges : this.edges;
    if (this.smoothLines === 'lighter') {
      body.smooth.material = body.waiting ? this.waitingLighterEdges : this.lighterEdges;
    } else {
      body.smooth.material = body.sharp.material;
    }
    body.smooth.visible = this.smoothLines !== 'hidden';
  }

  /**
   * Hides the bodies `keys` names, and shows every other one (F-109). A
   * hidden body stays loaded, so it shows again at once.
   */
  setHidden(keys: Iterable<string>): void {
    this.hidden = new Set(keys);
    for (const [key, { group }] of this.bodies) {
      group.visible = !this.hidden.has(key);
    }
    this.dashes();
  }

  /** Makes the dashes fit the size of what the ghost shows. */
  private dashes(): void {
    const box = this.expand(new Box3());
    if (!box.isEmpty()) {
      const dash = Math.max(box.getSize(new Vector3()).length() * DASH, MIN_DASH);
      for (const material of this.lineMaterials()) {
        material.dashSize = dash;
        material.gapSize = dash * 0.6;
      }
    }
  }

  /** How many bodies it shows. */
  get size(): number {
    return this.shown().length;
  }

  /** The bodies it shows: all but the hidden ones. */
  private shown(): Body[] {
    return [...this.bodies.values()].filter((body) => body.group.visible);
  }

  /** The body `key` as it stands, for the labels on it (F-109), or `null` when it does not show. */
  body(key: string): { group: Group; parsed: ParsedMesh } | null {
    const body = this.bodies.get(key);
    return body?.group.visible ? body : null;
  }

  /** The bodies it shows, for the cut of the section view (F-109). */
  cuttable(): { key: string; group: Group; mesh: Mesh; parsed: ParsedMesh }[] {
    return [...this.bodies].filter(([, { group }]) => group.visible).map(([key, { group, mesh, parsed }]) => ({ key, group, mesh, parsed }));
  }

  /** How many of them wait for a rebuild, for tests. */
  get waiting(): number {
    return this.shown().filter((b) => b.waiting).length;
  }

  /** The length of a dash, in mm, for tests. */
  get dash(): number {
    return this.edges.dashSize;
  }

  /** Grows `box` around what the ghost shows, or around those of its bodies that `keys` names, and returns it. */
  expand(box: Box3, keys?: ReadonlySet<string>): Box3 {
    for (const [key, { group }] of this.bodies) {
      if (group.visible && (keys?.has(key) ?? true)) {
        box.expandByObject(group);
      }
    }
    return box;
  }

  setColor(color: string): void {
    for (const material of this.materials()) {
      material.color.set(color);
    }
  }

  /** Cuts the ghost where the section view cuts the model, or not with `null`. */
  setClipping(planes: Plane[] | null): void {
    for (const material of this.materials()) {
      material.clippingPlanes = planes;
      material.needsUpdate = true;
    }
  }

  dispose(): void {
    this.set([]);
    for (const material of this.materials()) {
      material.dispose();
    }
  }

  private materials(): (MeshStandardMaterial | LineDashedMaterial)[] {
    return [this.faces, this.waitingFaces, ...this.lineMaterials()];
  }

  private lineMaterials(): LineDashedMaterial[] {
    return [this.edges, this.waitingEdges, this.lighterEdges, this.waitingLighterEdges];
  }
}
