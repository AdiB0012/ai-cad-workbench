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
import { edgeSegments } from './mesh';
import type { SceneBody } from './scene';

/** How see-through the ghost is. */
const OPACITY = 0.35;

/** How see-through a ghost part is while it waits for a rebuild: its mesh may be out of date. */
const WAITING_OPACITY = 0.12;

/** A dash's length as a share of the ghost's size, so the dashes look the same at any size in mm. */
const DASH = 1 / 60;

/** The shortest dash, in mm. */
const MIN_DASH = 0.05;

/** What the layer keeps of one body. */
interface Body {
  group: Group;
  mesh: Mesh;
  edges: LineSegments;
  waiting: boolean;
}

function faces(opacity: number): MeshStandardMaterial {
  return new MeshStandardMaterial({
    roughness: 0.6,
    metalness: 0.05,
    transparent: true,
    opacity,
    depthWrite: false,
    // Where the ghost lies on a face of the model, the ghost shows.
    polygonOffset: true,
    polygonOffsetFactor: -1,
    polygonOffsetUnits: -1,
  });
}

export class GhostLayer {
  /** What the scene draws: one group per body. */
  readonly group = new Group();
  private readonly bodies = new Map<string, Body>();
  /** The handles of the bodies whose part the user hid (F-109). */
  private hidden = new Set<string>();
  private readonly faces = faces(OPACITY);
  private readonly waitingFaces = faces(WAITING_OPACITY);
  private readonly edges = new LineDashedMaterial({ dashSize: 1, gapSize: 0.6 });
  private readonly waitingEdges = new LineDashedMaterial({ dashSize: 1, gapSize: 0.6, transparent: true, opacity: 0.35 });

  constructor() {
    this.group.name = 'ghost';
  }

  /**
   * Draws `bodies`, and nothing else; an empty list takes the ghost away.
   * A handle drawn before keeps its geometry. A body whose part waits for
   * a rebuild draws fainter.
   */
  set(bodies: SceneBody[]): void {
    const listed = new Set(bodies.map((b) => b.handle));
    for (const [handle, body] of this.bodies) {
      if (!listed.has(handle)) {
        this.group.remove(body.group);
        body.mesh.geometry.dispose();
        body.edges.geometry.dispose();
        this.bodies.delete(handle);
      }
    }
    for (const { handle, mesh: parsed, waiting } of bodies) {
      let body = this.bodies.get(handle);
      if (!body) {
        const geometry = new BufferGeometry();
        geometry.setAttribute('position', new BufferAttribute(parsed.positions, 3));
        geometry.setAttribute('normal', new BufferAttribute(parsed.normals, 3));
        geometry.setIndex(new BufferAttribute(parsed.triangles, 1));
        geometry.computeBoundingSphere();
        const lines = new BufferGeometry();
        lines.setAttribute('position', new BufferAttribute(edgeSegments(parsed), 3));
        const mesh = new Mesh(geometry, this.faces);
        const edges = new LineSegments(lines, this.edges);
        edges.computeLineDistances();
        // After the model, so the ghost lies over it.
        mesh.renderOrder = 1;
        edges.renderOrder = 2;
        const group = new Group();
        group.name = `ghost:${handle}`;
        group.add(mesh, edges);
        body = { group, mesh, edges, waiting };
        this.bodies.set(handle, body);
        this.group.add(group);
      }
      body.waiting = waiting;
      body.mesh.material = waiting ? this.waitingFaces : this.faces;
      body.edges.material = waiting ? this.waitingEdges : this.edges;
      body.group.visible = !this.hidden.has(handle);
    }
    this.dashes();
  }

  /**
   * Hides the bodies `handles` names, and shows every other one (F-109). A
   * hidden body stays loaded, so it shows again at once.
   */
  setHidden(handles: Iterable<string>): void {
    this.hidden = new Set(handles);
    for (const [handle, { group }] of this.bodies) {
      group.visible = !this.hidden.has(handle);
    }
    this.dashes();
  }

  /** Makes the dashes fit the size of what the ghost shows. */
  private dashes(): void {
    const box = this.expand(new Box3());
    if (!box.isEmpty()) {
      const dash = Math.max(box.getSize(new Vector3()).length() * DASH, MIN_DASH);
      for (const material of [this.edges, this.waitingEdges]) {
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

  /** How many of them wait for a rebuild, for tests. */
  get waiting(): number {
    return this.shown().filter((b) => b.waiting).length;
  }

  /** The length of a dash, in mm, for tests. */
  get dash(): number {
    return this.edges.dashSize;
  }

  /** Grows `box` around what the ghost shows, and returns it. */
  expand(box: Box3): Box3 {
    for (const { group } of this.shown()) {
      box.expandByObject(group);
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
    return [this.faces, this.waitingFaces, this.edges, this.waitingEdges];
  }
}
