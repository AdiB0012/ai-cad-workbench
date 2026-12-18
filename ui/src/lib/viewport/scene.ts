// The 3D viewport (docs/architecture.md, "Viewport"). It draws what the core
// sends and computes no geometry of its own: each body's mesh comes from the
// geometry worker through the mesh:// scheme (AD-05, F-109).
import {
  Box3,
  BufferAttribute,
  BufferGeometry,
  Color,
  DirectionalLight,
  GridHelper,
  Group,
  HemisphereLight,
  LineBasicMaterial,
  LineSegments,
  type Material,
  Mesh,
  MeshStandardMaterial,
  PerspectiveCamera,
  Scene,
  Sphere,
  Vector3,
  WebGLRenderer,
} from 'three';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import { edgeSegments, type ParsedMesh } from './mesh';

/** Colours the scene takes from the theme's CSS variables. */
export interface SceneColors {
  grid: string;
  gridMajor: string;
  /** The model's faces. */
  model: string;
  /** The lines where two faces meet. */
  modelEdge: string;
}

/** One body to draw. */
export interface SceneBody {
  /** The mesh's handle: the same handle is the same mesh. */
  handle: string;
  mesh: ParsedMesh;
  /** Its part waits for a rebuild, so the mesh may be out of date. */
  waiting: boolean;
}

/** How see-through a body is while its part waits for a rebuild. */
const WAITING_OPACITY = 0.4;

/** "Fit view" leaves this share of the view around the model. */
const FIT_MARGIN = 1.15;

/** The build plane: 300 mm across in 10 mm squares. Lengths are millimetres (NF-21). */
const GRID_SIZE_MM = 300;
const GRID_DIVISIONS = 30;

/** Where "Fit view" puts the camera while the scene is empty: an iso view of the plane. */
const HOME_POSITION = new Vector3(260, -260, 200);
const HOME_TARGET = new Vector3(0, 0, 0);

/**
 * Whether this webview offers WebGL 2 (spec section 3, "Graphics"). It probes
 * a throw-away canvas: a context made on the real canvas would fix its
 * attributes before the renderer asks for its own.
 */
export function hasWebGL2(): boolean {
  try {
    const gl = document.createElement('canvas').getContext('webgl2');
    gl?.getExtension('WEBGL_lose_context')?.loseContext();
    return gl !== null;
  } catch {
    return false;
  }
}

/**
 * One Three.js scene on one canvas. It renders on demand, after the camera
 * moves or the size or theme changes, so an idle window costs no GPU time.
 */
export class ViewportScene {
  private readonly renderer: WebGLRenderer;
  private readonly scene = new Scene();
  private readonly camera = new PerspectiveCamera(35, 1, 0.5, 20_000);
  private readonly controls: OrbitControls;
  private grid: GridHelper | null = null;
  private frame = 0;
  /** What is drawn, by handle. */
  private readonly bodies = new Map<string, { group: Group; mesh: Mesh; edges: LineSegments }>();
  // Shared by every body; their colours follow the theme.
  private readonly faces = new MeshStandardMaterial({
    roughness: 0.6,
    metalness: 0.05,
    // Edges are drawn on the faces' outline: push the faces back a little so
    // the lines win the depth test.
    polygonOffset: true,
    polygonOffsetFactor: 1,
    polygonOffsetUnits: 1,
  });
  private readonly waitingFaces = this.faces.clone();
  private readonly edges = new LineBasicMaterial();
  private readonly waitingEdges = this.edges.clone();

  constructor(canvas: HTMLCanvasElement, colors: SceneColors) {
    this.renderer = new WebGLRenderer({ canvas, antialias: true, alpha: true, powerPreference: 'high-performance' });
    this.renderer.setClearColor(new Color(0x000000), 0);
    // Sharp on high-DPI screens (NF-20).
    this.renderer.setPixelRatio(window.devicePixelRatio);

    // CAD convention: Z points up, as in build123d.
    this.camera.up.set(0, 0, 1);
    this.controls = new OrbitControls(this.camera, canvas);
    this.controls.enableDamping = false;
    this.controls.addEventListener('change', () => this.requestRender());

    // Light from the sky, and a headlight that turns with the camera, so
    // the faces the user looks at are never in the dark.
    this.scene.add(new HemisphereLight(0xffffff, 0x8a8a93, 2.2));
    const headlight = new DirectionalLight(0xffffff, 1.6);
    headlight.position.set(0.3, 0.5, 1);
    this.camera.add(headlight);
    this.scene.add(this.camera);

    for (const material of [this.waitingFaces, this.waitingEdges]) {
      material.transparent = true;
      material.opacity = WAITING_OPACITY;
      material.depthWrite = false;
    }

    this.setColors(colors);
    this.fitView();
  }

  /**
   * Draws `bodies` and nothing else. A handle drawn before keeps its
   * geometry; one no longer listed is removed and freed. When the first
   * bodies appear in an empty scene, the view fits them.
   */
  setBodies(bodies: SceneBody[]): void {
    const wasEmpty = this.bodies.size === 0;
    const listed = new Set(bodies.map((b) => b.handle));
    for (const [handle, drawn] of this.bodies) {
      if (!listed.has(handle)) {
        this.scene.remove(drawn.group);
        drawn.mesh.geometry.dispose();
        drawn.edges.geometry.dispose();
        this.bodies.delete(handle);
      }
    }
    for (const body of bodies) {
      let drawn = this.bodies.get(body.handle);
      if (!drawn) {
        drawn = this.draw(body.mesh);
        drawn.group.name = body.handle;
        this.bodies.set(body.handle, drawn);
        this.scene.add(drawn.group);
      }
      drawn.mesh.material = body.waiting ? this.waitingFaces : this.faces;
      drawn.edges.material = body.waiting ? this.waitingEdges : this.edges;
    }
    if (wasEmpty && this.bodies.size > 0) {
      this.fitView();
    }
    this.requestRender();
  }

  /** The bodies and triangles drawn, for tests and the status bar. */
  get drawn(): { bodies: number; triangles: number } {
    let triangles = 0;
    for (const { mesh } of this.bodies.values()) {
      triangles += (mesh.geometry.index?.count ?? 0) / 3;
    }
    return { bodies: this.bodies.size, triangles };
  }

  private draw(parsed: ParsedMesh): { group: Group; mesh: Mesh; edges: LineSegments } {
    const geometry = new BufferGeometry();
    geometry.setAttribute('position', new BufferAttribute(parsed.positions, 3));
    geometry.setAttribute('normal', new BufferAttribute(parsed.normals, 3));
    geometry.setIndex(new BufferAttribute(parsed.triangles, 1));
    geometry.computeBoundingSphere();
    const lines = new BufferGeometry();
    lines.setAttribute('position', new BufferAttribute(edgeSegments(parsed), 3));
    const group = new Group();
    const mesh = new Mesh(geometry, this.faces);
    const edges = new LineSegments(lines, this.edges);
    group.add(mesh, edges);
    return { group, mesh, edges };
  }

  /** Redraws the plane in the theme's colours. */
  setColors(colors: SceneColors): void {
    if (this.grid) {
      this.scene.remove(this.grid);
      this.grid.geometry.dispose();
      (this.grid.material as Material).dispose();
    }
    const grid = new GridHelper(GRID_SIZE_MM, GRID_DIVISIONS, new Color(colors.gridMajor), new Color(colors.grid));
    // GridHelper lies in XZ; turn it into the XY build plane.
    grid.rotation.x = Math.PI / 2;
    this.grid = grid;
    this.scene.add(grid);
    for (const material of [this.faces, this.waitingFaces]) {
      material.color.set(colors.model);
    }
    for (const material of [this.edges, this.waitingEdges]) {
      material.color.set(colors.modelEdge);
    }
    this.requestRender();
  }

  /**
   * Looks at every body drawn from the iso direction, close enough that they
   * fill the view. With no bodies, the camera goes back to the iso view of
   * the plane.
   */
  fitView(): void {
    const box = new Box3();
    for (const { group } of this.bodies.values()) {
      box.expandByObject(group);
    }
    if (box.isEmpty()) {
      this.camera.position.copy(HOME_POSITION);
      this.controls.target.copy(HOME_TARGET);
    } else {
      const sphere = box.getBoundingSphere(new Sphere());
      // The narrower of the two view angles decides the distance.
      const vertical = (this.camera.fov * Math.PI) / 180;
      const horizontal = 2 * Math.atan(Math.tan(vertical / 2) * this.camera.aspect);
      const angle = Math.min(vertical, horizontal);
      const distance = (Math.max(sphere.radius, 1) * FIT_MARGIN) / Math.sin(angle / 2);
      const direction = HOME_POSITION.clone().sub(HOME_TARGET).normalize();
      this.camera.position.copy(sphere.center).addScaledVector(direction, distance);
      this.controls.target.copy(sphere.center);
    }
    this.controls.update();
    this.requestRender();
  }

  /** Matches the drawing buffer to the canvas's size in CSS pixels. */
  resize(width: number, height: number): void {
    if (width <= 0 || height <= 0) {
      return;
    }
    this.renderer.setPixelRatio(window.devicePixelRatio);
    this.renderer.setSize(width, height, false);
    this.camera.aspect = width / height;
    this.camera.updateProjectionMatrix();
    this.requestRender();
  }

  private requestRender(): void {
    if (this.frame !== 0) {
      return;
    }
    this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      this.renderer.render(this.scene, this.camera);
    });
  }

  dispose(): void {
    if (this.frame !== 0) {
      cancelAnimationFrame(this.frame);
      this.frame = 0;
    }
    this.controls.dispose();
    if (this.grid) {
      this.grid.geometry.dispose();
      (this.grid.material as Material).dispose();
    }
    this.setBodies([]);
    for (const material of [this.faces, this.waitingFaces, this.edges, this.waitingEdges]) {
      material.dispose();
    }
    this.renderer.dispose();
  }
}
