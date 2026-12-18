// The 3D viewport (docs/architecture.md, "Viewport"). It draws what the core
// sends and computes no geometry of its own. Meshes arrive with ACW-30
// through the mesh:// scheme; the shell shows the build plane and the camera.
import {
  Color,
  GridHelper,
  type Material,
  PerspectiveCamera,
  Scene,
  Vector3,
  WebGLRenderer,
} from 'three';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';

/** Colours the scene takes from the theme's CSS variables. */
export interface SceneColors {
  grid: string;
  gridMajor: string;
}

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

    this.setColors(colors);
    this.fitView();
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
    this.requestRender();
  }

  /** Puts the camera back to the iso view of the plane. */
  fitView(): void {
    this.camera.position.copy(HOME_POSITION);
    this.controls.target.copy(HOME_TARGET);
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
    this.renderer.dispose();
  }
}
