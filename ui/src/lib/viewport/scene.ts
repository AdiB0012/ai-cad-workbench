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
  type Matrix4,
  Mesh,
  MeshBasicMaterial,
  MeshStandardMaterial,
  PerspectiveCamera,
  Plane,
  Ray,
  Raycaster,
  Scene,
  Sphere,
  Vector2,
  Vector3,
  WebGLRenderer,
} from 'three';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import { LineMaterial } from 'three/addons/lines/LineMaterial.js';
import { LineSegments2 } from 'three/addons/lines/LineSegments2.js';
import { LineSegmentsGeometry } from 'three/addons/lines/LineSegmentsGeometry.js';
import type { BoughtItem, Pose, Sheet, Vec3 } from '../core';
import type { Spread } from './apart.svelte';
import { BlueprintLayer, facingOf, placeOf, type Px, shrink, type SheetDrawing, type SheetImage } from './blueprints';
import { ClashLayer, type ClashDrawing } from './clash';
import { Cover } from './cover';
import { boughtPaint, CutLayer, partPaint, spanOf, type CutBody, type CutColors, type CutPaint } from './cut';
import { GhostLayer } from './ghost';
import { inTheWay, type StandingBody } from './hiding';
import { shapeOf, type FaceShape } from './face-shape';
import type { Point, Rect } from './label-places';
import { pixelAt } from './label';
import { MarkLayer, type Marks } from './marks';
import { faceOf, LIGHTER_SHARE, type ParsedMesh, type SmoothLines } from './mesh';
import { OverhangMap, type PrintWay } from './overhang';
import { PICTURE_HEIGHT, PICTURE_WIDTH, pictureImage, pictureScene, pictureTarget } from './picture';
import { PlateLayer, type PlateDrawing } from './plate';
import { matrixOf, stand } from './pose';
import { type Axis, clipPlane, hides, type Section, wayOf } from './section';
import { SkeletonLayer, type SkeletonMark } from './skeleton';
import { type ShapeEdges, Shapes } from './shapes';
import { edgeSpots, faceSpots, type Spot } from './spots';
import { TraceLayer, type TraceDrawing } from './traces';
import { TrailLayer } from './trails';
import { directionOf, showing, viewOf, type StandardView } from './views';

/** Colours the scene takes from the theme's CSS variables. */
export interface SceneColors {
  grid: string;
  gridMajor: string;
  /** The model's faces. */
  model: string;
  /** The faces of standard parts, such as a screw (F-401). */
  standardPart: string;
  /** The lines where two faces meet. */
  modelEdge: string;
  /** What the section view fills a cut with, by part and by kind of bought part. */
  cut: CutColors;
  /** A face picked for measuring. */
  picked: string;
  /** The ghost of a change that waits for the user (F-205). */
  ghost: string;
  /** The skeleton's planes, axes, points and spaces (F-117). */
  skeleton: string;
  /** The plate behind an element's name. */
  label: string;
  /** The print plate a part lies on, and what must stay free of it (F-801). */
  plate: string;
  zone: string;
  /** What two parts share, and a gap between them that is too narrow (F-112). */
  overlap: string;
  close: string;
  /** The words and symbols over the model. */
  ink: string;
  /** The overhang map: what does not lean out, then each step up to a ceiling (F-600). */
  overhang: string[];
}

/** One face of one body: the body's key in the scene and the face's number in its mesh. */
export interface FaceAt {
  body: string;
  face: number;
}

/** One edge of one body, by the two faces it lies between. */
export interface EdgeAt {
  body: string;
  faces: [number, number];
}

/** The edges of one body between any face of `a` and any face of `b`. */
export interface EdgesBetween {
  body: string;
  a: number[];
  b: number[];
}

/** The one edge `at`, as edges between two sets of faces. */
export function betweenFaces({ body, faces: [a, b] }: EdgeAt): EdgesBetween {
  return { body, a: [a], b: [b] };
}

/** What a label speaks of: a face or an edge of a body of the model, or of the ghost. */
export type LabelPlace = { ghost: boolean } & ({ face: FaceAt } | { edge: EdgesBetween });

/** A spot a label may point at, on a body of the model or of the ghost. */
export interface BodySpot extends Spot {
  ghost: boolean;
  body: string;
  /** The face it lies on; `null` for a spot of an edge. */
  face: number | null;
}

const NONE: ReadonlySet<string> = new Set();

/** A face this far from edge-on, as the cosine of its angle, looks at the viewer: a bore does so all round, seen along its axis. */
const FACING = 0.005;

/** How far in front of a point, in pixels on the screen, something counts as covering it. */
const COVER_SLACK_PX = 1.5;

/**
 * How far the largest edge of a body must reach on the screen, in CSS
 * pixels, for its sharp and its smooth lines to be drawn. The edges of a
 * screw in a whole car would only darken it, and to draw the lines of a
 * thousand of them would take more of each frame than all the rest (NF-01).
 */
const LEAST_SHARP_PX = 5;
const LEAST_SMOOTH_PX = 12;

/** How near to an edge, in CSS pixels, a click picks the edge and not the face. */
const EDGE_PICK_PX = 5;

/** One line around a cut: the face of the body it lies on, and the point of it that was clicked, where the body stands. */
export interface CutLineAt {
  body: string;
  face: number;
  at: Vec3;
}

/** Where the camera is: what it looks at, the way from there to it, of length 1, and how far away it is, in mm. */
export interface Viewpoint {
  target: Vector3;
  direction: Vector3;
  distance: number;
}

/** One body to draw. */
export interface SceneBody {
  /** Names the body: the same key is the same mesh, here or elsewhere (see `Stand`). */
  key: string;
  /** Where it stands, or `null` for a body as modeled (F-111). */
  pose: Pose | null;
  mesh: ParsedMesh;
  /** Its part waits for a rebuild, so the mesh may be out of date. */
  waiting: boolean;
  /** Standard parts: bought parts shown for reference, in their own colour (F-401). */
  standard: boolean;
}

/** Some of a body's edges as the scene draws them: the sharp ones, or the smooth ones. */
interface DrawnEdges {
  lines: LineSegments;
  /** The edge each segment of `lines` belongs to. */
  segmentEdge: Uint32Array;
  /** How far the largest of them reaches, in mm. */
  reach: number;
  /** Whether the view draws them where they are large enough to be seen. */
  wanted: boolean;
}

/** What the scene keeps of one body: its faces and its edges. */
interface Drawn {
  group: Group;
  mesh: Mesh;
  sharp: DrawnEdges;
  /** The borders between smoothly joined faces, which the view may draw lighter or not at all (F-109). */
  smooth: DrawnEdges;
  parsed: ParsedMesh;
  /** The mesh as it was loaded: a moved shock is drawn with another one. */
  loaded: ParsedMesh;
  /** Where it stands while the parts are not apart. */
  pose: Pose | null;
  /** Its part waits for a rebuild. */
  waiting: boolean;
  /** It shows standard parts. */
  standard: boolean;
}

/** A body in view near a line of sight. */
interface NearBody {
  key: string;
  drawn: Drawn;
  /** From the view into the mesh's own frame. */
  back: Matrix4;
}

/** How see-through a body is while its part waits for a rebuild. */
const WAITING_OPACITY = 0.4;

/** How solid the fill of a cut is in a body that is drawn see-through, and in the ghost: it has to be read there too. */
const SEE_THROUGH_CUT = 0.55;
const GHOST_CUT = 0.45;

/** How see-through every body is in the transparent view. */
const TRANSPARENT_OPACITY = 0.3;

/** How faint a body is while the view shows a collision of two others, and how faint its edges are (F-112). */
const FAINT_OPACITY = 0.07;
const FAINT_EDGE_OPACITY = 0.14;

/** A collision shows with this much around the smaller of its two things, so the other one is in the picture too. */
const CLASH_ROOM = 1.5;

/**
 * When lighter lines and the marks of picked edges are drawn among what is
 * see-through: before every face, as the sharp edges are, so a face in front
 * dims all of them alike. The marks come second, to lie over the lines.
 */
const LIGHTER_ORDER = -2;
const MARK_ORDER = -1;

/** Where a picked line of a cut is drawn: after the cuts. */
const CUT_MARK_ORDER = 1;

/** A face, or edges, drawn over their body. */
type Mark = Mesh | LineSegments;

/** "Fit view" leaves this share of the view around the model. */
const FIT_MARGIN = 1.15;

/** A face shown from a check's finding is framed as at least this big, so a sliver does not fill the view. */
const FOCUS_MIN_RADIUS_MM = 5;

/** Beside a card with fixes, the faces show with this much of the part around them, since a fix changes more than they are. */
const FIX_ROOM = 2;

/** A card over the view is taken to cover this share of its width at most: in a narrow window it covers the faces whatever the camera does. */
const CARD_MOST = 0.6;

/** Which bought part's cut lies over which: a component holds shafts and bearings, a gear sits round a shaft, and a screw goes through all the others. */
const LAID_OVER: BoughtItem['kind'][] = ['component', 'bearing', 'heat_insert', 'nut', 'gear', 'shaft', 'screw'];

/** The build plane: at least 300 mm across, in 10 mm squares. Lengths are millimetres (NF-21). */
const GRID_SIZE_MM = 300;
const GRID_STEP_MM = 10;
/** The ground under an assembly grows by this much at a time, up to the largest. */
const GROUND_STEP_MM = 100;
const GROUND_MAX_MM = 2000;

/** How far the camera stays from the middle of the plane while the scene is empty, in mm. */
const HOME_DISTANCE_MM = 420;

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
  /** How far the grid reaches from side to side, in mm. */
  private across = GRID_SIZE_MM;
  private colors!: SceneColors;
  private frame = 0;
  /** What is drawn, by key. */
  private readonly bodies = new Map<string, Drawn>();
  /** The shapes of the bodies, which those of one mesh share. */
  private readonly shapes = new Shapes();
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
  private readonly standardFaces = this.standardMaterial();
  private readonly waitingStandardFaces = this.standardMaterial();
  private readonly edges = new LineBasicMaterial();
  private readonly waitingEdges = this.edges.clone();
  /** The lines between smoothly joined faces while they are lighter than sharp edges. */
  private readonly lighterEdges = this.edges.clone();
  private readonly waitingLighterEdges = this.edges.clone();
  private smoothLines: SmoothLines = 'lighter';
  /** The bodies a collision in view is not about (F-112). */
  private readonly faintFaces = this.faces.clone();
  private readonly faintEdges = this.edges.clone();
  /** Of each of several bodies that stand aside. */
  private readonly asideFaces = this.faces.clone();
  private readonly asideEdges = this.edges.clone();
  /** The one clipping plane, moved in place as the cut moves. */
  private readonly plane = new Plane();
  private section: Section | null = null;
  /** What fills the cuts the section view makes (F-109). */
  private readonly cut = new CutLayer(this.plane);
  /** How the cut of each body is filled, by its key. One without an entry is a part's. */
  private paints: ReadonlyMap<string, CutPaint> = new Map();
  /** What shows, or where, has changed since the cuts were worked out: they are before the next frame, or once somebody asks. */
  private cutStale = false;
  /** The bodies the plane went through when `oncut` was told last. */
  private cutTold = '';
  /** Called when the plane goes through other bodies than before, with their keys. */
  oncut: ((bodies: string[]) => void) | null = null;
  private transparent = false;
  /** What is picked to be measured, drawn over its bodies. */
  private readonly pickedFaces = new MeshBasicMaterial({
    polygonOffset: true,
    polygonOffsetFactor: -1,
    polygonOffsetUnits: -1,
  });
  private highlights: Mark[] = [];
  /** The selection, drawn over its bodies (F-110). */
  private readonly selectedFaces = new MeshBasicMaterial({
    polygonOffset: true,
    polygonOffsetFactor: -1,
    polygonOffsetUnits: -1,
    transparent: true,
    opacity: 0.55,
    // What stands inside a see-through body, such as a ghost, shows through its mark too.
    depthWrite: false,
  });
  /** Selected and picked edges. Solid, but drawn with the see-through lines: a lighter line lies under the mark, not over it. */
  private readonly selectedEdges = new LineBasicMaterial({ transparent: true });
  /** Picked lines around a cut, over its outline and over what is cut beside them. Not clipped: they lie on the plane that clips the rest. */
  private readonly pickedCuts = new LineMaterial({ linewidth: 3, transparent: true, depthWrite: false, polygonOffset: true, polygonOffsetFactor: -4, polygonOffsetUnits: -64 });
  private selectionMarks: Mark[] = [];
  /** The face that is dragged, drawn where the drag has taken it (F-107). */
  private pulled: { at: FaceAt; mark: Mark; normal: Vector3 } | null = null;
  private readonly raycaster = new Raycaster();
  /**
   * The ghost of a change that waits for the user's decision (F-205): the
   * staged meshes, see-through in the accent colour over the model, with
   * dashed edges. It cannot be picked.
   */
  private readonly ghost = new GhostLayer();
  /** The named planes, axes, points and spaces the parts stand on, in Assemble mode (F-117). */
  private readonly skeleton = new SkeletonLayer();
  /** The plate the part prints on, in Print prep (F-801). It takes the grid's place. */
  private readonly plate = new PlateLayer();
  /** The images the user laid on planes, to model along (F-700). */
  private readonly blueprints = new BlueprintLayer();
  private readonly traces = new TraceLayer();
  /** Where the model balances, how it prints and which part is which, in Analyze mode (F-600). */
  private readonly marks = new MarkLayer();
  /** The faces in steps of colour by how far they lean out, in Analyze mode (F-600). */
  private readonly overhang = new OverhangMap();
  /** The parts of an assembly that is apart, each with its way, and how much of it is drawn (F-109). */
  /** The bodies the user drags over the plate, and how far they are from where they stand. */
  private dragged: { keys: ReadonlySet<string>; by: Vec3 } | null = null;
  /** The bodies a moved joint puts elsewhere than they stand (F-111). */
  private moved: ReadonlyMap<string, Pose> = new Map();
  private spreads: Spread[] = [];
  private share = 0;
  private readonly trails = new TrailLayer();
  /** The collision of two parts the view shows (F-112). */
  private readonly clash = new ClashLayer();
  private clashMarks: Mark[] = [];
  /** The faces a gap that is too narrow lies between. */
  private readonly clashFaces = new MeshBasicMaterial({
    polygonOffset: true,
    polygonOffsetFactor: -1,
    polygonOffsetUnits: -1,
    transparent: true,
    opacity: 0.45,
    depthWrite: false,
  });
  /** The bodies a waiting change replaces: drawn see-through, like a part that waits. */
  private replaced = new Set<string>();
  /** The bodies that stand aside for those `behind` them, which a click then reaches, and whether it also passes the ones `around` the view. */
  private aside: { bodies: ReadonlySet<string>; behind: ReadonlySet<string>; around: boolean } = { bodies: NONE, behind: NONE, around: false };
  /** The bodies the line of sight goes through while a click is looked up. */
  private passed: ReadonlySet<string> = NONE;
  /** The bodies of hidden parts: kept, but neither drawn nor picked, cut or fitted (F-109). */
  private hidden = new Set<string>();
  /** Called when the camera moved: by the user, or by the scene for a view or a fit. */
  onmove: ((byUser: boolean) => void) | null = null;
  /** Called after a frame was drawn. */
  private readonly followers = new Set<() => void>();
  /** What hides a label's spot, by the mesh, made when the first label asks. */
  private readonly covers = new WeakMap<ParsedMesh, Cover>();
  /** Where labels may point on the faces asked about, by the mesh. */
  private readonly facesKnown = new WeakMap<ParsedMesh, Map<number, Spot[]>>();
  /** The scene places the camera now, so the move is not the user's. */
  private placing = false;

  constructor(canvas: HTMLCanvasElement, colors: SceneColors) {
    this.renderer = new WebGLRenderer({ canvas, antialias: true, alpha: true, stencil: true, powerPreference: 'high-performance' });
    this.renderer.setClearColor(new Color(0x000000), 0);
    // Sharp on high-DPI screens (NF-20).
    this.renderer.setPixelRatio(window.devicePixelRatio);

    // The system can take the graphics card away for a while. Once it is
    // back, the canvas is empty until the next frame, and none may be due.
    canvas.addEventListener('webglcontextrestored', this.restored);

    // The scene itself never moves. Left to work out its place, it would do
    // so for every body in it, in every frame.
    this.scene.matrixAutoUpdate = false;

    // CAD convention: Z points up, as in build123d.
    this.camera.up.set(0, 0, 1);
    this.controls = new OrbitControls(this.camera, canvas);
    this.controls.enableDamping = false;
    this.controls.addEventListener('change', () => {
      this.requestRender();
      this.onmove?.(!this.placing);
    });

    // Light from the sky, and a headlight that turns with the camera, so
    // the faces the user looks at are never in the dark.
    this.scene.add(new HemisphereLight(0xffffff, 0x8a8a93, 2.2));
    const headlight = new DirectionalLight(0xffffff, 1.6);
    headlight.position.set(0.3, 0.5, 1);
    this.camera.add(headlight);
    this.scene.add(this.camera);
    this.scene.add(this.blueprints.group, this.traces.group, this.ghost.group, this.skeleton.group, this.plate.group, this.trails.lines, this.marks.group, this.clash.group, this.cut.group);

    // Cuts apply to the model only, not to the build plane.
    this.renderer.localClippingEnabled = true;
    this.look();
    this.setColors(colors);
    this.lookFrom('iso');
  }

  /**
   * Draws `bodies` and nothing else. A body drawn before keeps its
   * geometry, also when it stands elsewhere now; one no longer listed is
   * removed and freed. The camera stays: `Framing` says when it moves.
   */
  setBodies(bodies: SceneBody[]): void {
    const listed = new Set(bodies.map((b) => b.key));
    for (const [key, drawn] of this.bodies) {
      if (!listed.has(key)) {
        const elsewhere = (mark: Mark) => {
          if (mark.parent !== drawn.group) return true;
          dropMark(mark);
          return false;
        };
        this.highlights = this.highlights.filter(elsewhere);
        this.selectionMarks = this.selectionMarks.filter(elsewhere);
        this.clashMarks = this.clashMarks.filter(elsewhere);
        if (this.pulled && !elsewhere(this.pulled.mark)) this.pulled = null;
        this.scene.remove(drawn.group);
        this.shapes.leave(drawn.parsed);
        this.bodies.delete(key);
      }
    }
    for (const body of bodies) {
      let drawn = this.bodies.get(body.key);
      if (!drawn) {
        drawn = this.draw(body.mesh);
        drawn.group.name = body.key;
        this.bodies.set(body.key, drawn);
        this.scene.add(drawn.group);
      }
      drawn.pose = body.pose;
      drawn.waiting = body.waiting;
      drawn.standard = body.standard;
      this.dress(body.key, drawn);
    }
    // Only now: a body that is new may have the mesh of one that went.
    this.shapes.sweep();
    this.settle();
  }

  /**
   * Draws the parts apart: each of `spreads` at `share` of its way, from 0,
   * where it stands, to 1, where every one is free. An empty list puts all of
   * them back. Only the picture changes: a body keeps its pose, and with a
   * share of 0 it is drawn at that very pose.
   */
  setApart(spreads: Spread[], share: number): void {
    this.spreads = spreads;
    this.share = share;
    this.settle();
  }

  /**
   * Draws the bodies of `poses`, by their keys, where a moved joint puts them
   * (F-111), and all others where they stand. `meshes` are those of the bodies
   * that have another shape there: a shock gets shorter. Only the picture
   * changes: a body keeps its pose, so what is measured on it is measured there.
   */
  setMoved(poses: ReadonlyMap<string, Pose>, meshes: ReadonlyMap<string, ParsedMesh> = new Map()): void {
    const other = [...this.bodies].filter(([key, drawn]) => (meshes.get(key) ?? drawn.loaded) !== drawn.parsed);
    if (poses.size === 0 && this.moved.size === 0 && other.length === 0) return;
    this.moved = poses;
    for (const [key, drawn] of other) this.reshape(drawn, meshes.get(key) ?? drawn.loaded);
    this.shapes.sweep();
    this.settle();
  }

  /** Draws `drawn` as `mesh`, which has the same faces and edges elsewhere. What marks them goes along. */
  private reshape(drawn: Drawn, mesh: ParsedMesh): void {
    const shape = this.shapes.take(mesh);
    const before = drawn.mesh.geometry.getAttribute('position');
    this.shapes.leave(drawn.parsed);
    drawn.parsed = mesh;
    drawn.mesh.geometry = shape.faces;
    drawn.sharp.lines.geometry = shape.sharp.geometry;
    drawn.smooth.lines.geometry = shape.smooth.geometry;
    for (const mark of [...this.selectionMarks, ...this.highlights]) {
      if (mark.parent !== drawn.group) continue;
      const between = mark.userData.between as EdgesBetween | undefined;
      if (between) mark.geometry.setAttribute('position', new BufferAttribute(pointsBetween(mesh, between), 3));
      else if (mark.geometry.getAttribute('position') === before) mark.geometry.setAttribute('position', shape.faces.getAttribute('position'));
    }
  }

  /** Draws the bodies `keys` moved by `by` from where they stand, or all of them back for `null`: what the user drags over the plate (F-511). */
  setDragged(keys: ReadonlySet<string>, by: Vec3 | null): void {
    if (by === null && this.dragged === null) return;
    this.dragged = by && { keys, by };
    this.settle();
  }

  /** Whether a drag turns the view, or belongs to what the user holds. */
  set turnable(on: boolean) {
    this.controls.enabled = on;
  }

  /** Where the line of sight through the point `x`, `y` of the canvas meets the level plane at the height `z`, or `null` where it does not. */
  levelAt(x: number, y: number, z: number): Vec3 | null {
    this.aimRay(x, y);
    return this.raycaster.ray.intersectPlane(new Plane(new Vector3(0, 0, 1), -z), new Vector3())?.toArray() ?? null;
  }

  /** Puts each body where it stands, where a moved joint puts it, or on its way from there while the parts are apart. */
  private settle(): void {
    const ways = new Map(this.share > 0 ? this.spreads.flatMap(({ keys, by }) => keys.map((key) => [key, by] as const)) : []);
    for (const [key, drawn] of this.bodies) {
      const by = ways.get(key);
      const held = this.dragged?.keys.has(key) ? new Vector3(...this.dragged.by) : undefined;
      stand(drawn.group, this.moved.get(key) ?? drawn.pose, by ? new Vector3(...by).multiplyScalar(this.share) : held);
    }
    this.trails.set(this.spreads, this.share, this.spreads.length > 0 ? this.box().getSize(new Vector3()).length() : 0);
    this.showGrid();
    this.cutStale = true;
    this.requestRender();
  }

  /**
   * The faces of standard parts. They are pushed back less than a body's, so
   * a screw head flush with the body's top shows, and still less than the
   * lines.
   */
  private standardMaterial(): MeshStandardMaterial {
    const material = this.faces.clone();
    material.polygonOffsetFactor = 0.5;
    material.polygonOffsetUnits = 0.5;
    return material;
  }

  /**
   * Gives a body the materials of its state: see-through while its part
   * waits, a change replaces it or a collision in view is about it, and
   * faint while one is about others. Of several that stand aside, each is
   * fainter the more there are, or what they stand aside for would be lost
   * behind them.
   */
  private dress(key: string, drawn: Drawn): void {
    this.cutStale = true;
    const clash = this.clash.shown;
    if (clash && !clash.things.some((keys) => keys.has(key))) {
      drawn.mesh.material = this.faintFaces;
      drawn.sharp.lines.material = this.faintEdges;
      drawn.smooth.wanted = false;
      drawn.group.visible = !this.hidden.has(key);
      return;
    }
    if (this.aside.bodies.size > 1 && this.aside.bodies.has(key) && this.replaced.has(key)) {
      drawn.mesh.material = this.asideFaces;
      drawn.sharp.lines.material = this.asideEdges;
      drawn.smooth.wanted = false;
      drawn.group.visible = !this.hidden.has(key);
      return;
    }
    const away = drawn.waiting || this.replaced.has(key) || (clash !== null && !this.stuck(key));
    const map = drawn.standard ? null : this.overhang.material(key, away);
    // On the overhang map a part nobody knows the print direction of has no colour: it steps back.
    const dim = away || (this.overhang.shown && !drawn.standard && map === null);
    if (drawn.standard) {
      drawn.mesh.material = dim ? this.waitingStandardFaces : this.standardFaces;
    } else {
      drawn.mesh.material = map ?? (dim ? this.waitingFaces : this.faces);
    }
    drawn.sharp.lines.material = dim ? this.waitingEdges : this.edges;
    if (this.smoothLines === 'lighter') {
      drawn.smooth.lines.material = dim ? this.waitingLighterEdges : this.lighterEdges;
    } else {
      drawn.smooth.lines.material = drawn.sharp.lines.material;
    }
    drawn.smooth.wanted = this.smoothLines !== 'hidden';
    drawn.group.visible = !this.hidden.has(key);
  }

  /** Whether the finding in view is about this body and draws it solid. */
  private stuck(key: string): boolean {
    const clash = this.clash.shown;
    return !!clash?.solid && clash.things[0].has(key);
  }

  /**
   * Hides the bodies `keys` names and the ghost's bodies `ghosts` names,
   * and shows every other one (F-109). A hidden body keeps its geometry, so
   * showing it again costs nothing. It takes no click and no cut, and no
   * view makes room for it.
   */
  setHidden(keys: Iterable<string>, ghosts: Iterable<string>): void {
    this.hidden = new Set(keys);
    this.ghost.setHidden(ghosts);
    for (const [key, drawn] of this.bodies) {
      this.dress(key, drawn);
    }
    this.requestRender();
  }

  /** The bodies in view, by key: all but the hidden ones. */
  private shown(): [string, Drawn][] {
    return [...this.bodies].filter(([key]) => !this.hidden.has(key));
  }

  /** Draws the bodies `keys` names see-through: those a waiting change replaces (F-205). */
  setReplaced(keys: Iterable<string>): void {
    this.replaced = new Set(keys);
    for (const [key, drawn] of this.bodies) {
      this.dress(key, drawn);
    }
    this.requestRender();
  }

  /**
   * Lets a click through `bodies`, which are see-through, when one of
   * `behind` lies there: what the user sees through them is what they mean
   * (F-205). With `around` it also goes through those that reach out of the
   * picture: the view stands among them, so no click there is for them.
   */
  setAside(bodies: ReadonlySet<string>, behind: ReadonlySet<string>, around: boolean): void {
    this.aside = { bodies, behind, around };
    this.thinAside();
    for (const [key, drawn] of this.bodies) {
      this.dress(key, drawn);
    }
    this.requestRender();
  }

  /** Draws the bodies that stand aside so see-through that all of them in a row hide as much as one. */
  private thinAside(): void {
    const each = (opacity: number) => ({ transparent: true, opacity: shareOfOne(opacity, this.aside.bodies.size), depthWrite: false });
    Object.assign(this.asideFaces, each(faceLook(this.transparent, true).opacity));
    Object.assign(this.asideEdges, each(faceLook(false, true).opacity));
  }

  /** What `look` finds under a click, as {@link setAside} has it. */
  private pastAside<T extends { body: string }>(look: () => T | null): T | null {
    const { bodies, behind, around } = this.aside;
    if (bodies.size === 0) return look();
    const past = (passed: ReadonlySet<string>) => {
      this.passed = passed;
      const found = look();
      this.passed = NONE;
      return found;
    };
    const found = past(bodies);
    if (found && behind.has(found.body)) return found;
    return around ? past(new Set([...bodies].filter((key) => !this.holds(new Set([key]))))) : look();
  }

  /**
   * Draws `bodies` as the ghost of a waiting change, and nothing else
   * there; an empty list takes the ghost away (F-205). A body whose part
   * waits for a rebuild draws fainter.
   */
  setGhost(bodies: SceneBody[]): void {
    this.ghost.set(bodies);
    this.cutStale = true;
    this.requestRender();
  }

  /**
   * Shows the collision `drawing` (F-112): its two things see-through, or
   * the first one solid, what they share or the gap between them marked, and
   * every other body faint.
   * `null` draws the model as it was.
   */
  setClash(drawing: ClashDrawing | null): void {
    if (drawing === null && this.clash.shown === null) return;
    this.clashMarks.forEach(dropMark);
    this.clash.set(drawing);
    this.clashFaces.color.set(this.colors[drawing?.kind ?? 'close']);
    this.clashMarks = (drawing?.faces ?? []).map((at) => this.faceMark(at, this.clashFaces)).filter((mark) => mark !== null);
    for (const [key, drawn] of this.bodies) {
      this.dress(key, drawn);
    }
    this.requestRender();
  }

  /** The collision in view: its solid bodies where it has any, all its bodies, the faint ones, its marked faces and the triangles of what its things share, for tests. */
  get clashing(): { solid?: number; things: number; faint: number; faces: number; triangles: number } | null {
    const clash = this.clash.shown;
    if (!clash) return null;
    const about = this.shown().filter(([key]) => clash.things.some((keys) => keys.has(key))).length;
    const solid = clash.solid ? { solid: this.shown().filter(([, { mesh }]) => mesh.material === this.faces || mesh.material === this.standardFaces).length } : {};
    return { ...solid, things: about, faint: this.shown().length - about, faces: this.clashMarks.length, triangles: (clash.shape?.mesh.triangles.length ?? 0) / 3 };
  }

  /**
   * Looks at the collision in view from where the camera looks now: at the
   * smaller of its two things, with room around it, and the marked spot, in
   * what is left of the picture below a line that covers `covered` CSS
   * pixels at its top.
   */
  frameClash(covered = 0): void {
    const clash = this.clash.shown;
    if (!clash) return;
    const spot = clash.at ? new Box3().setFromCenterAndSize(new Vector3(...clash.at), new Vector3().setScalar(2 * clash.reach)) : new Box3();
    const [smaller = spot] = clash.things
      .map((keys) => this.boxOf(keys))
      .filter((box) => !box.isEmpty())
      .sort((a, b) => a.getSize(new Vector3()).length() - b.getSize(new Vector3()).length());
    const { center, radius } = smaller.union(spot).getBoundingSphere(new Sphere());
    this.placeBeside(center, this.direction(), Math.max(CLASH_ROOM * radius, FOCUS_MIN_RADIUS_MM), { top: covered });
  }

  /**
   * Draws the elements `marks` of the skeleton, sized to what is in view,
   * and nothing else of it; an empty list takes the skeleton away (F-117).
   */
  setSkeleton(marks: SkeletonMark[]): void {
    this.skeleton.set(marks, this.box());
    this.requestRender();
  }

  /** Draws the blueprints `drawings`, each with its picture of `images`, and nothing else of them (F-700). */
  setBlueprints(drawings: SheetDrawing[], images: ReadonlyMap<string, SheetImage>): void {
    this.blueprints.set(drawings, images);
    this.requestRender();
  }

  /** Draws the lines traced on blueprints and what goes with them, and nothing else of them (F-101). */
  setTraces(drawing: TraceDrawing): void {
    this.traces.set(drawing);
    this.requestRender();
  }

  /** What it draws of them, for tests. */
  get traced(): TraceDrawing {
    return this.traces.shown;
  }

  /** The blueprints in view, for tests. */
  get sheets(): SheetDrawing[] {
    return this.blueprints.shown;
  }

  /** How much smaller the picture of an image of `size` pixels is than the image, for this graphics card. */
  shrunk(size: [number, number]): number {
    return shrink(size, this.renderer.capabilities.maxTextureSize);
  }

  /** The nearest blueprint under the point `x`, `y` of the canvas, in CSS pixels, and which of its pixels that is. */
  pickSheet(x: number, y: number): { id: string; px: Px } | null {
    const { clientWidth: width, clientHeight: height } = this.renderer.domElement;
    if (width === 0 || height === 0) {
      return null;
    }
    this.camera.updateMatrixWorld();
    this.raycaster.setFromCamera(new Vector2((x / width) * 2 - 1, 1 - (y / height) * 2), this.camera);
    const { origin, direction } = this.raycaster.ray;
    return this.blueprints.meet(origin, direction);
  }

  /**
   * Looks straight at the blueprint `id`, all of it, from the standard view
   * `view`, in what is left of the picture beside a form that covers
   * `covered` CSS pixels at its left. Says whether it is there.
   */
  frameSheet(id: string, view: StandardView, covered = 0): boolean {
    const drawing = this.blueprints.shown.find((d) => d.id === id);
    if (!drawing) return false;
    const { sheet, size_px } = drawing;
    const middle = placeOf(sheet, [size_px[0] / 2, size_px[1] / 2]);
    const radius = Math.max((Math.hypot(...size_px) * sheet.mm_per_px) / 2, 1);
    this.placeBeside(middle, directionOf(view), radius, { left: covered });
    return true;
  }

  /**
   * Moves the camera so that a blueprint that lay at `was` and lies at `now`
   * stays where it is on the screen: once the user has typed how large it
   * really is, the model behind it changes its size and the image does not
   * jump away from the pointer. Says whether it could: one that faces
   * another way cannot stay.
   */
  followSheet(was: Sheet, now: Sheet): boolean {
    if (facingOf(was).dot(facingOf(now)) < 1 - 1e-9) return false;
    const by = now.mm_per_px / was.mm_per_px;
    const { target, direction, distance } = this.viewpoint;
    const moved = target.sub(new Vector3(...was.corner_mm)).multiplyScalar(by).add(new Vector3(...now.corner_mm));
    this.place(moved, direction, distance * by);
    return true;
  }

  /** Draws the plate a part prints on in the grid's place, or the grid again with `null` (F-801). */
  setPlate(drawing: PlateDrawing | null): void {
    this.plate.set(drawing);
    this.showGrid();
    this.requestRender();
  }

  /** Draws `marks` of Analyze mode over the model, and nothing else of it (F-600). */
  setMarks(marks: Marks): void {
    this.marks.set(marks);
    this.requestRender();
  }

  /** What Analyze mode has drawn over the model, for tests. */
  get marksShown(): Marks {
    return this.marks.shown;
  }

  /**
   * Draws the faces of the bodies in steps of colour by how far they lean
   * out over nothing, with the limit at `limit` degrees (F-600). `ways` says
   * how each body prints, by its key, or `null` where nobody knows. With
   * `null` for all of them the faces are plain again.
   */
  setOverhang(limit: number, ways: ReadonlyMap<string, PrintWay | null> | null): void {
    this.overhang.set(limit, ways);
    for (const [key, drawn] of this.bodies) {
      this.dress(key, drawn);
    }
    this.requestRender();
  }

  /** Whether a plate shows. */
  get plated(): boolean {
    return this.plate.shown;
  }

  /** How many elements of the skeleton show, for the legend and for tests. */
  get elements(): number {
    return this.skeleton.size;
  }

  /** The bodies the ghost shows, for the legend and for tests. */
  get ghosted(): number {
    return this.ghost.size;
  }

  /** The bodies and triangles drawn, and how many of the bodies are standard parts, for tests and the status bar. */
  get drawn(): { bodies: number; triangles: number; standardParts: number } {
    let triangles = 0;
    let standardParts = 0;
    const shown = this.shown();
    for (const [, { mesh, standard }] of shown) {
      triangles += (mesh.geometry.index?.count ?? 0) / 3;
      standardParts += standard ? 1 : 0;
    }
    return { bodies: shown.length, triangles, standardParts };
  }

  /** How many things the graphics card was told to draw for the last frame, for tests: each costs time, however small it is (NF-01). */
  get calls(): number {
    return this.renderer.info.render.calls;
  }

  /** Cuts the model, or shows it whole with `null`. */
  setSection(section: Section | null): void {
    const was = this.section !== null;
    this.section = section;
    if (section) {
      // Moving the cut changes only the plane: no material is rebuilt.
      this.plane.copy(clipPlane(section));
    }
    this.cutStale = true;
    if (was !== (section !== null)) {
      this.look();
    } else {
      this.requestRender();
    }
  }

  /** Says how the cut of each body is filled, by its key. */
  setPaints(paints: ReadonlyMap<string, CutPaint>): void {
    this.paints = paints;
    this.cutStale = true;
    this.requestRender();
  }

  /** Works the cuts out for what shows now, if anything changed since. */
  private cutNow(): CutLayer {
    if (!this.cutStale) return this.cut;
    this.cutStale = false;
    const clash = this.clash.shown;
    const bodies: CutBody[] = [];
    if (this.section) {
      // A collision in view is about two things: the faint ones beside them have no cut to look at.
      const model = this.shown().filter(([key]) => !clash || clash.things.some((keys) => keys.has(key)));
      for (const [key, { mesh, group, parsed, waiting, standard }] of model) {
        const seeThrough = this.transparent || waiting || this.replaced.has(key) || (clash !== null && !this.stuck(key));
        bodies.push({
          key,
          mesh: parsed,
          geometry: mesh.geometry,
          matrix: group.matrixWorld,
          cover: () => this.coverOf(parsed),
          paint: this.paints.get(key) ?? (standard ? boughtPaint('component') : partPaint(0)),
          opacity: seeThrough ? SEE_THROUGH_CUT : 1,
          ghost: false,
        });
      }
      // The smallest things last, so a screw shows in its insert and both show in the part.
      const rank = ({ paint: { color } }: CutBody) => (typeof color === 'number' || color === 'plain' ? -1 : LAID_OVER.indexOf(color));
      bodies.sort((a, b) => rank(a) - rank(b));
      for (const { key, mesh, group, parsed } of this.ghost.cuttable()) {
        bodies.push({ key: `ghost|${key}`, mesh: parsed, geometry: mesh.geometry, matrix: group.matrixWorld, cover: () => this.coverOf(parsed), paint: partPaint(1), opacity: GHOST_CUT, ghost: true });
      }
    }
    this.cut.set(this.section, bodies, this.box());
    const told = this.cut.cutting;
    if (told.join('\n') !== this.cutTold) {
      this.cutTold = told.join('\n');
      this.oncut?.(told);
    }
    return this.cut;
  }

  /** The bodies the plane goes through, by key, or none without a cut. */
  get cutting(): string[] {
    return this.cutNow().cutting;
  }

  /** The corners of the frame around the plane, in turn, or `null` without a cut. */
  get frameAround(): Vec3[] | null {
    return this.cutNow().around;
  }

  /** Where the way from the camera through the point `x`, `y` of the canvas meets the plane of the cut, or `null` when it does not. */
  private onCut(x: number, y: number): Vector3 | null {
    if (!this.section) return null;
    this.aimRay(x, y);
    return this.raycaster.ray.intersectPlane(this.plane, new Vector3());
  }

  /** Points the raycaster from the camera through the point `x`, `y` of the canvas. */
  private aimRay(x: number, y: number): void {
    const { clientWidth, clientHeight } = this.renderer.domElement;
    // The camera may have moved since the last frame was drawn.
    this.camera.updateMatrixWorld();
    this.raycaster.setFromCamera(new Vector2((x / clientWidth) * 2 - 1, 1 - (y / clientHeight) * 2), this.camera);
  }

  /** Whether the filled cut of a body, but for those `besides` answers true for, lies on the way from the camera to `point`, clearly before it. */
  private behindCut(point: Vector3, slack: number, besides?: (key: string) => boolean): boolean {
    if (!this.section) return false;
    const eye = this.camera.position;
    const way = point.clone().sub(eye);
    const depth = way.length();
    const met = new Ray(eye.clone(), way.normalize()).intersectPlane(this.plane, new Vector3());
    return met !== null && met.distanceTo(eye) < depth - slack && this.cutNow().bodyAt(met, besides) !== null;
  }

  /** The body whose cut shows under the point `x`, `y` of the canvas, or `null`. */
  pickCut(x: number, y: number): string | null {
    const met = this.onCut(x, y);
    if (!met) return null;
    const body = this.cutNow().bodyAt(met);
    if (body !== null && this.passed.has(body)) return null;
    const front = body === null ? null : this.hitAt(x, y);
    return front && front.distance < met.distanceTo(this.camera.position) ? null : body;
  }

  /** The line around a cut within a few pixels of the point `x`, `y` of the canvas, or `null`. */
  pickCutLine(x: number, y: number): CutLineAt | null {
    if (!this.section) return null;
    this.camera.updateMatrixWorld();
    const { clientWidth: width, clientHeight: height } = this.renderer.domElement;
    const bodies = this.bodiesAt(x, y, EDGE_PICK_PX);
    let best: (CutLineAt & { distance: number }) | null = null;
    this.cutNow().lines((body, face, from, to) => {
      const near = this.nearLine([x, y], from, to, [width, height]);
      if (!near || (best && near.distance >= best.distance) || this.covered(near.point, height, bodies)) return;
      best = { body, face, at: near.point.toArray(), distance: near.distance };
    });
    // The closure sets it, which the compiler does not follow.
    const found = best as (CutLineAt & { distance: number }) | null;
    return found && { body: found.body, face: found.face, at: found.at };
  }

  /** Draws every body see-through, or solid again. */
  setTransparent(on: boolean): void {
    if (this.transparent !== on) {
      this.transparent = on;
      this.look();
    }
  }

  /** Draws the lines between smoothly joined faces like sharp edges, lighter, or not at all (F-109). */
  setSmoothLines(how: SmoothLines): void {
    this.smoothLines = how;
    this.ghost.setSmoothLines(how);
    for (const [key, drawn] of this.bodies) {
      this.dress(key, drawn);
    }
    this.requestRender();
  }

  /** The box around the bodies in view and the ghost, in mm. */
  private box(): Box3 {
    const box = new Box3();
    for (const [, { mesh }] of this.shown()) {
      box.expandByObject(mesh);
    }
    return this.ghost.expand(box);
  }

  /** Where the bodies drawn begin and end along `axis`, in mm, or `null` with none. */
  extent(axis: Axis): [number, number] | null {
    return this.extentAlong(wayOf(axis));
  }

  /** The same along any `way`, of length 1. */
  extentAlong(way: Vec3): [number, number] | null {
    const box = this.box();
    return box.isEmpty() ? null : spanOf(box, way);
  }

  /** Where each body in view is drawn: the box around it, in mm. Tests look whether two of them are apart. */
  boxes(): { key: string; min: number[]; max: number[] }[] {
    return this.shown().map(([key, { mesh }]) => {
      const { min, max } = new Box3().setFromObject(mesh, true);
      return { key, min: min.toArray(), max: max.toArray() };
    });
  }

  /**
   * The face under the point `x`, `y` of the canvas, in CSS pixels, or
   * `null`. What the section view hides cannot be picked, nor can a hidden
   * body.
   */
  pick(x: number, y: number): FaceAt | null {
    return this.pastAside(() => this.faceAt(x, y));
  }

  /** The face there, as far as the bodies in {@link passed} let the line of sight through. */
  private faceAt(x: number, y: number): FaceAt | null {
    const hit = this.hitAt(x, y);
    // The solid inside of a part that is cut open lies before what is behind it.
    return hit && this.pickCut(x, y) === null ? { body: hit.body, face: hit.face } : null;
  }

  /** The body under the point `x`, `y` of the canvas, and where on it: what a drag takes hold of. */
  grab(x: number, y: number): { body: string; at: Vec3 } | null {
    const hit = this.pick(x, y) && this.hitAt(x, y);
    return hit && { body: hit.body, at: this.raycaster.ray.at(hit.distance, new Vector3()).toArray() };
  }

  /** The nearest face the section does not hide under the point `x`, `y` of the canvas, as if a cut were open. */
  private hitAt(x: number, y: number): (FaceAt & { distance: number }) | null {
    const { clientWidth, clientHeight } = this.renderer.domElement;
    if (clientWidth === 0 || clientHeight === 0) {
      return null;
    }
    const near = this.bodiesAt(x, y);
    const { origin, direction } = this.raycaster.ray;
    return this.faceOn(near, origin, direction);
  }

  /** The bodies in view that a line of sight up to `slack` CSS pixels around the point `x`, `y` of the canvas may meet. It points the raycaster there. */
  private bodiesAt(x: number, y: number, slack = 0): NearBody[] {
    this.aimRay(x, y);
    const { ray } = this.raycaster;
    const pixel = slack * pixelAt(this.renderer.domElement.clientHeight, this.camera.fov);
    const near: NearBody[] = [];
    for (const [key, drawn] of this.shown()) {
      if (this.passed.has(key)) continue;
      const { center, radius } = drawn.mesh.geometry.boundingSphere!;
      const middle = center.clone().applyMatrix4(drawn.group.matrixWorld);
      // A pixel covers most at the far end of the body.
      if (ray.distanceToPoint(middle) > radius + pixel * (middle.distanceTo(ray.origin) + radius)) continue;
      near.push({ key, drawn, back: drawn.group.matrixWorld.clone().invert() });
    }
    return near;
  }

  /** The nearest face of the bodies `near` that the section does not hide, from `eye` in the direction `way`, of length 1, up to `reach` mm away. */
  private faceOn(near: NearBody[], eye: Vector3, way: Vector3, reach = Infinity): (FaceAt & { distance: number }) | null {
    const { section } = this;
    const gone = section ? (distance: number) => hides(section, eye.clone().addScaledVector(way, distance)) : undefined;
    let nearest: (FaceAt & { distance: number }) | null = null;
    for (const { key, drawn, back } of near) {
      const from = eye.clone().applyMatrix4(back).toArray();
      const hit = this.coverOf(drawn.parsed).first(from, way.clone().transformDirection(back).toArray(), nearest?.distance ?? reach, gone);
      if (hit) nearest = { body: key, face: faceOf(drawn.parsed.faceStart, hit.triangle), distance: hit.share };
    }
    return nearest;
  }

  /**
   * The edge or face under the point `x`, `y` of the canvas, in CSS
   * pixels, or `null`. An edge within a few pixels on the screen wins over
   * the face it bounds, at any depth, unless a face lies in front of it.
   * What the section view hides cannot be picked, nor can a hidden body or
   * a line that the view does not draw.
   */
  pickEdgeOrFace(x: number, y: number): FaceAt | EdgeAt | null {
    return this.pastAside(() => this.edgeOrFaceAt(x, y));
  }

  /** The same, as {@link faceAt}. */
  private edgeOrFaceAt(x: number, y: number): FaceAt | EdgeAt | null {
    const face = this.faceAt(x, y);
    const canvas = this.renderer.domElement;
    const width = canvas.clientWidth;
    const height = canvas.clientHeight;
    if (width === 0 || height === 0) {
      return face;
    }
    const a = new Vector3();
    const b = new Vector3();
    this.showLines();
    const bodies = this.bodiesAt(x, y, EDGE_PICK_PX);
    const lines: { body: Drawn; key: string; edge: number; point: Vector3; distance: number }[] = [];
    for (const { key, drawn } of bodies) {
      for (const { lines: drawnLines, segmentEdge } of [drawn.sharp, drawn.smooth]) {
        if (!drawnLines.visible) continue;
        const points = drawnLines.geometry.getAttribute('position');
        for (let segment = 0; segment < segmentEdge.length; segment += 1) {
          a.fromBufferAttribute(points, 2 * segment).applyMatrix4(drawn.group.matrixWorld);
          b.fromBufferAttribute(points, 2 * segment + 1).applyMatrix4(drawn.group.matrixWorld);
          const near = this.nearLine([x, y], a, b, [width, height]);
          if (near) lines.push({ body: drawn, key, edge: segmentEdge[segment]!, ...near });
        }
      }
    }
    // The nearest first: what covers a line is looked for until one shows.
    lines.sort((one, other) => one.distance - other.distance);
    const best = lines.find(({ point }) => !(this.section && hides(this.section, point)) && !this.covered(point, height, bodies));
    if (!best) {
      return face;
    }
    const { edgeFaces } = best.body.parsed;
    return { body: best.key, faces: [edgeFaces[2 * best.edge]!, edgeFaces[2 * best.edge + 1]!] };
  }

  /**
   * The point of the line from `a` to `b` next to the point `x`, `y` of the
   * canvas, when it is within a few pixels of it on the screen. `size` is the
   * canvas's: to ask the page for it at every line would take most of a click.
   */
  private nearLine([x, y]: Px, a: Vector3, b: Vector3, [width, height]: Px): { point: Vector3; distance: number } | null {
    const onScreen = (v: Vector3): [number, number, number] => {
      const p = v.clone().project(this.camera);
      return [((p.x + 1) / 2) * width, ((1 - p.y) / 2) * height, p.z];
    };
    const [ax, ay, az] = onScreen(a);
    const [bx, by, bz] = onScreen(b);
    // Behind the camera or beyond its far plane.
    if (Math.abs(az) > 1 || Math.abs(bz) > 1) {
      return null;
    }
    const dx = bx - ax;
    const dy = by - ay;
    const length = dx * dx + dy * dy;
    const along = length > 0 ? Math.min(Math.max(((x - ax) * dx + (y - ay) * dy) / length, 0), 1) : 0;
    const distance = Math.hypot(ax + along * dx - x, ay + along * dy - y);
    return distance > EDGE_PICK_PX ? null : { point: a.clone().lerp(b, along), distance };
  }

  /**
   * Whether a face of `bodies` the section does not hide, or a filled cut, lies in front of `point`. An
   * edge lies on its own faces, so a face counts only when it is nearer by
   * more than about a pixel and a half: a thin wall's far edge stays hidden.
   */
  private covered(point: Vector3, height: number, bodies: NearBody[]): boolean {
    const eye = this.camera.position;
    const towards = point.clone().sub(eye);
    const depth = towards.length();
    const pixel = (2 * depth * Math.tan((this.camera.fov * Math.PI) / 360)) / height;
    if (this.behindCut(point, 1.5 * pixel)) {
      return true;
    }
    return this.faceOn(bodies, eye, towards.normalize(), depth - 1.5 * pixel) !== null;
  }

  /** The plane or the axis of a face where its body is drawn, or `null` for one that has neither. */
  shapeAt({ body, face }: FaceAt): FaceShape | null {
    const drawn = this.bodies.get(body);
    const shape = drawn && shapeOf(drawn.parsed, face);
    if (!shape) return null;
    const point = new Vector3(...shape.point).applyMatrix4(drawn.group.matrixWorld).toArray();
    const turned = (way: Vec3) => new Vector3(...way).transformDirection(drawn.group.matrixWorld).toArray();
    return shape.kind === 'flat' ? { kind: 'flat', point, normal: turned(shape.normal) } : { kind: 'round', point, axis: turned(shape.axis) };
  }

  /** How far along the line through `point` in the direction `way`, of length 1, it is nearest to the point `x`, `y` of the canvas, in mm. */
  alongLine(point: Vec3, way: Vec3, x: number, y: number): number {
    this.aimRay(x, y);
    const { origin, direction } = this.raycaster.ray;
    const line = new Vector3(...way);
    const apart = new Vector3(...point).sub(origin);
    const across = direction.dot(line);
    return (across * direction.dot(apart) - line.dot(apart)) / Math.max(1 - across * across, 1e-6);
  }

  /** How many millimetres one CSS pixel covers at `point`, square to the view. */
  mmAt(point: Vec3): number {
    const depth = new Vector3(...point).applyMatrix4(this.camera.matrixWorldInverse).z;
    return -depth * pixelAt(this.renderer.domElement.clientHeight, this.camera.fov);
  }

  /** Where the plane of the cut shows under the point `x`, `y` of the canvas, or `null`. */
  planeAt(x: number, y: number): Vec3 | null {
    return this.onCut(x, y)?.toArray() ?? null;
  }

  /** A face drawn over its body in `material`, or `null` when the view does not have it. */
  private faceMark({ body, face }: FaceAt, material: MeshBasicMaterial): Mark | null {
    const drawn = this.bodies.get(body);
    const from = drawn?.parsed.faceStart[face];
    const to = drawn?.parsed.faceStart[face + 1];
    if (!drawn || from === undefined || to === undefined) {
      return null;
    }
    const geometry = new BufferGeometry();
    geometry.setAttribute('position', drawn.mesh.geometry.getAttribute('position'));
    geometry.setIndex(new BufferAttribute(drawn.parsed.triangles.slice(from * 3, to * 3), 1));
    const mark = new Mesh(geometry, material);
    drawn.group.add(mark);
    return mark;
  }

  /** The edges between two sets of faces, drawn over their body in `material`, or `null` when it has none. */
  private edgeMark(between: EdgesBetween, material: LineBasicMaterial): Mark | null {
    const drawn = this.bodies.get(between.body);
    if (!drawn) {
      return null;
    }
    const points = pointsBetween(drawn.parsed, between);
    if (points.length === 0) {
      return null;
    }
    const geometry = new BufferGeometry();
    geometry.setAttribute('position', new BufferAttribute(points, 3));
    const mark = new LineSegments(geometry, material);
    mark.userData.between = between;
    mark.renderOrder = MARK_ORDER;
    drawn.group.add(mark);
    return mark;
  }

  /** A picked line around a cut, or `null` once the plane does not go through its face any more. */
  private cutMark({ body, face, at }: CutLineAt): Mark | null {
    const line = this.cutNow().lineOn(body, face, at);
    if (!line) return null;
    const mark = new LineSegments2(new LineSegmentsGeometry().setPositions(line.points), this.pickedCuts);
    mark.renderOrder = CUT_MARK_ORDER;
    this.bodies.get(body)!.group.add(mark);
    return mark;
  }

  /** The line of the cut as it is now on the face of `line`, next to where that was picked, or `null` when the plane goes past the face. */
  cutLineAt({ body, face, at }: CutLineAt): CutLineAt | null {
    if (!this.section) return null;
    const line = this.cutNow().lineOn(body, face, at);
    return line && { body, face, at: line.at };
  }

  /** The plane of the cut at `line` as the core takes it: where the part stands at its place, or with `asModeled` in the part's own space. */
  planeOf({ body, at }: CutLineAt, asModeled: boolean): { at_mm: Vec3; normal_unit: Vec3 } | null {
    const drawn = this.bodies.get(body);
    if (!drawn || !this.section) return null;
    const { way, at: along } = this.section;
    const normal = new Vector3(...way);
    // The line's point comes from the mesh. The plane itself is exact.
    const point = new Vector3(...at);
    point.addScaledVector(normal, along - point.dot(normal));
    // Back from where the view shows the part: on its plate, or away from the others.
    const back = matrixOf(asModeled ? null : drawn.pose).multiply(drawn.group.matrixWorld.clone().invert());
    return { at_mm: point.applyMatrix4(back).toArray(), normal_unit: normal.transformDirection(back).toArray() };
  }

  /** Draws the selection: faces, and the edges between two sets of faces. */
  setSelected(faces: FaceAt[], edges: EdgesBetween[]): void {
    this.selectionMarks.forEach(dropMark);
    this.selectionMarks = [
      ...faces.map((at) => this.faceMark(at, this.selectedFaces)),
      ...edges.map((at) => this.edgeMark(at, this.selectedEdges)),
    ].filter((mark) => mark !== null);
    this.requestRender();
  }

  /** How many faces and edges the selection marks, for tests. */
  get marked(): number {
    return this.selectionMarks.length;
  }

  /** How many picked faces and edges the view draws, for tests. */
  get picked(): number {
    return this.highlights.length;
  }

  /** Draws the faces and edges in `picked` over their bodies, in the picked colour. */
  setPicked(picked: (FaceAt | EdgeAt | CutLineAt)[]): void {
    this.highlights.forEach(dropMark);
    const drawn = (at: FaceAt | EdgeAt | CutLineAt) =>
      'at' in at ? this.cutMark(at) : 'face' in at ? this.faceMark(at, this.pickedFaces) : this.edgeMark(betweenFaces(at), this.selectedEdges);
    this.highlights = picked
      .map(drawn)
      .filter((mark) => mark !== null);
    this.requestRender();
  }

  /** Draws the face `at` once more, `by` mm along its normal: where a drag has taken it, until the ghost is there too. `null` draws none. */
  setPulled(at: FaceAt | null, by = 0): void {
    if (this.pulled && (at?.body !== this.pulled.at.body || at.face !== this.pulled.at.face)) {
      dropMark(this.pulled.mark);
      this.pulled = null;
    }
    if (at && !this.pulled) {
      const mark = this.faceMark(at, this.selectedFaces);
      const normal = this.spotsOn({ ghost: false, face: at })[0]?.normal;
      if (!mark || !normal) return;
      this.pulled = { at, mark, normal: new Vector3(...normal) };
    }
    this.pulled?.mark.position.copy(this.pulled.normal).multiplyScalar(by);
    this.requestRender();
  }

  /** The spots a label at `place` may point at, the best one first: none when its body is not there. */
  spotsOn(place: LabelPlace): BodySpot[] {
    const { ghost } = place;
    const { body } = 'face' in place ? place.face : place.edge;
    const parsed = ghost ? this.ghost.body(body)?.parsed : this.bodies.get(body)?.parsed;
    if (!parsed) {
      return [];
    }
    const face = 'face' in place ? place.face.face : null;
    const spots = 'face' in place ? this.faceSpotsOf(parsed, place.face.face) : edgeSpots(parsed, place.edge.a, place.edge.b);
    return spots.map((spot) => ({ ...spot, ghost, body, face }));
  }

  /** The spots of a face, worked out once: each selection asks for those of every finding again. */
  private faceSpotsOf(parsed: ParsedMesh, face: number): Spot[] {
    const known = this.facesKnown.get(parsed) ?? new Map<number, Spot[]>();
    this.facesKnown.set(parsed, known);
    const spots = known.get(face) ?? faceSpots(parsed, face);
    known.set(face, spots);
    return spots;
  }

  /**
   * Whether `spot` shows: its face looks at the viewer, the section view
   * does not cut it off, and nothing lies in front of it. Its own part
   * always hides it, another one only while it is drawn solid. In the
   * transparent view nothing does.
   */
  sees({ ghost, body, at, normal }: BodySpot): boolean {
    const own = this.placed(ghost, body);
    if (!own) {
      return false;
    }
    const point = new Vector3(...at).applyMatrix4(own.group.matrixWorld);
    const eye = this.camera.position;
    const way = point.clone().sub(eye);
    if (this.section && hides(this.section, point)) {
      return false;
    }
    if (normal && new Vector3(...normal).transformDirection(own.group.matrixWorld).dot(way) > -FACING * way.length()) {
      return false;
    }
    if (this.transparent) {
      return true;
    }
    const reach = this.reach;
    const through = (key: string) => (ghost || key !== body) && (this.bodies.get(key)?.waiting === true || this.replaced.has(key));
    if (this.behindCut(point, (1 - reach) * way.length(), through)) {
      return false;
    }
    const section = this.section;
    const gone = section ? (share: number) => hides(section, eye.clone().addScaledVector(way, share)) : undefined;
    const before = this.shown().filter(([key]) => !through(key));
    return ![...(ghost ? [own] : []), ...before.map(([, drawn]) => drawn)].some(({ group, parsed }) => {
      const back = group.matrixWorld.clone().invert();
      return this.coverOf(parsed).crosses(eye.clone().applyMatrix4(back).toArray(), point.clone().applyMatrix4(back).toArray(), reach, gone);
    });
  }

  /** Up to which share of the way to a point something in front of it counts as covering it. */
  private get reach(): number {
    return 1 - (COVER_SLACK_PX * 2 * Math.tan((this.camera.fov * Math.PI) / 360)) / this.renderer.domElement.clientHeight;
  }

  /**
   * The bodies in view that hide too much of the bodies `keys`, those of one
   * part, from where the camera looks now (F-205): of the ghost, or of the
   * model where the ghost has none. Those that `through` names are
   * see-through already and hide nothing, nor does a part that waits for its
   * rebuild.
   */
  hiding(keys: ReadonlySet<string>, through: ReadonlySet<string>): string[] {
    const standing = (key: string, { group, parsed }: { group: Group; parsed: ParsedMesh }): StandingBody => ({ key, mesh: parsed, matrix: group.matrixWorld });
    const part = [...keys].flatMap((key) => {
      const body = this.ghost.body(key) ?? this.bodies.get(key);
      return body ? [standing(key, body)] : [];
    });
    const others = this.shown().filter(([key, { waiting }]) => !waiting && !through.has(key) && !keys.has(key));
    const section = this.section;
    return inTheWay(
      part,
      others.map(([key, drawn]) => standing(key, drawn)),
      {
        eye: this.camera.position,
        reach: this.reach,
        cut: (point) => section !== null && hides(section, point),
        coverOf: (mesh) => this.coverOf(mesh),
      },
    );
  }

  /** Where `spot` stands in the view, and which way its face looks there: `null` for a spot of an edge, and for a body that does not show. */
  standsAt({ ghost, body, at, normal }: BodySpot): { point: Vec3; way: Vec3 } | null {
    const own = this.placed(ghost, body);
    if (!own || !normal) return null;
    const { matrixWorld } = own.group;
    return { point: new Vector3(...at).applyMatrix4(matrixWorld).toArray(), way: new Vector3(...normal).transformDirection(matrixWorld).toArray() };
  }

  /** How `way`, of length 1, runs on the screen from `point`: its angle there, and how much of it shows, from 0 for straight at the viewer to 1. */
  runOnScreen(point: Vec3, way: Vec3): { angle: number; shows: number } {
    const [x, y] = this.screenPoint(point);
    // One millimetre is enough: only the angle counts, and how long it is beside one square to the view.
    const [ax, ay] = this.screenPoint([point[0] + way[0], point[1] + way[1], point[2] + way[2]]);
    return { angle: Math.atan2(ay - y, ax - x), shows: Math.hypot(ax - x, ay - y) * this.mmAt(point) };
  }

  /** Where `spot` lies on the canvas, in CSS pixels, or `null` off it. */
  spotOnScreen({ ghost, body, at }: BodySpot): Point | null {
    const own = this.placed(ghost, body);
    return own && this.onCanvas(new Vector3(...at).applyMatrix4(own.group.matrixWorld));
  }

  /** The box on the canvas around the body `key` of the model, or `null` when it does not show. */
  boxOnScreen(key: string): Rect | null {
    const { min, max } = this.boxOf([key]);
    if (min.x > max.x) return null;
    const corners = Array.from({ length: 8 }, (_, i) => this.screenPoint([i & 1 ? max.x : min.x, i & 2 ? max.y : min.y, i & 4 ? max.z : min.z]));
    const [xs, ys] = [corners.map(([x]) => x), corners.map(([, y]) => y)];
    const [left, top] = [Math.min(...xs), Math.min(...ys)];
    return { left, top, width: Math.max(...xs) - left, height: Math.max(...ys) - top };
  }

  /** The middle of all in view on the canvas, in CSS pixels. Labels stand away from it. */
  middleOnScreen(): Point {
    const box = this.box();
    const { clientWidth, clientHeight } = this.renderer.domElement;
    return (box.isEmpty() ? null : this.onCanvas(box.getCenter(new Vector3()))) ?? [clientWidth / 2, clientHeight / 2];
  }

  /** The point `at` on the canvas, or `null` when the picture does not hold it. */
  private onCanvas(at: Vector3): Point | null {
    const { x, y, z } = at.project(this.camera);
    if (Math.max(Math.abs(x), Math.abs(y), Math.abs(z)) > 1) {
      return null;
    }
    const { clientWidth, clientHeight } = this.renderer.domElement;
    return [((x + 1) / 2) * clientWidth, ((1 - y) / 2) * clientHeight];
  }

  /** The body `key` of the model or the ghost as it stands, or `null` when it does not show. */
  private placed(ghost: boolean, key: string): { group: Group; parsed: ParsedMesh } | null {
    if (ghost) {
      return this.ghost.body(key);
    }
    return this.hidden.has(key) ? null : (this.bodies.get(key) ?? null);
  }

  private coverOf(parsed: ParsedMesh): Cover {
    let cover = this.covers.get(parsed);
    if (!cover) {
      cover = new Cover(parsed);
      this.covers.set(parsed, cover);
    }
    return cover;
  }

  /** Where the point `at`, in mm, shows on the canvas, in CSS pixels. Tests click there. */
  screenPoint(at: [number, number, number]): [number, number] {
    const canvas = this.renderer.domElement;
    this.camera.updateMatrixWorld();
    const p = new Vector3(...at).project(this.camera);
    return [((p.x + 1) / 2) * canvas.clientWidth, ((1 - p.y) / 2) * canvas.clientHeight];
  }

  /** Sets every material for the section and the transparency, then redraws. */
  private look(): void {
    const planes = this.section ? [this.plane] : null;
    const looks: [Material, ReturnType<typeof faceLook>][] = [
      [this.faces, faceLook(this.transparent, false)],
      [this.waitingFaces, faceLook(this.transparent, true)],
      [this.standardFaces, faceLook(this.transparent, false)],
      [this.waitingStandardFaces, faceLook(this.transparent, true)],
      [this.waitingEdges, faceLook(false, true)],
      [this.lighterEdges, lighterLook(false)],
      [this.waitingLighterEdges, lighterLook(true)],
      [this.faintFaces, { transparent: true, opacity: FAINT_OPACITY, depthWrite: false }],
      [this.faintEdges, { transparent: true, opacity: FAINT_EDGE_OPACITY, depthWrite: false }],
    ];
    for (const [material, look] of looks) {
      Object.assign(material, look);
    }
    this.thinAside();
    for (const material of [
      this.faces,
      this.waitingFaces,
      this.standardFaces,
      this.waitingStandardFaces,
      this.edges,
      this.waitingEdges,
      this.lighterEdges,
      this.waitingLighterEdges,
      this.pickedFaces,
      this.selectedFaces,
      this.selectedEdges,
      this.faintFaces,
      this.faintEdges,
      this.asideFaces,
      this.asideEdges,
      this.clashFaces,
    ]) {
      material.clippingPlanes = planes;
      material.needsUpdate = true;
    }
    this.ghost.setClipping(planes);
    this.clash.setClipping(planes);
    this.overhang.setLook(planes, (waiting) => faceLook(this.transparent, waiting));
    for (const [key, drawn] of this.bodies) {
      this.dress(key, drawn);
    }
    this.requestRender();
  }

  private draw(parsed: ParsedMesh): Drawn {
    const shape = this.shapes.take(parsed);
    const edges = ({ geometry, segmentEdge, reach }: ShapeEdges): DrawnEdges => ({ lines: new LineSegments(geometry, this.edges), segmentEdge, reach, wanted: true });
    const [sharp, smooth] = [edges(shape.sharp), edges(shape.smooth)];
    smooth.lines.renderOrder = LIGHTER_ORDER;
    const group = new Group();
    const mesh = new Mesh(shape.faces, this.faces);
    group.add(mesh, sharp.lines, smooth.lines);
    // They stand where the group does, so no frame works their places out.
    for (const object of group.children) object.matrixAutoUpdate = false;
    return { group, mesh, sharp, smooth, parsed, loaded: parsed, pose: null, waiting: false, standard: false };
  }

  /**
   * Draws the build plane of a printer, or with `on` the ground of the
   * whole assembly, which reaches past everything in view (F-111). While the
   * parts are apart, it stays as it was.
   */
  setGround(on: boolean): void {
    if (on && this.share > 0) return;
    let across = GRID_SIZE_MM;
    const box = this.box();
    if (on && !box.isEmpty()) {
      const reach = Math.max(-box.min.x, box.max.x, -box.min.y, box.max.y);
      across = Math.min(Math.max(2 * Math.ceil(reach / GROUND_STEP_MM + 0.5) * GROUND_STEP_MM, GRID_SIZE_MM), GROUND_MAX_MM);
    }
    if (across !== this.across) {
      this.across = across;
      this.drawGrid();
      this.requestRender();
    }
  }

  private drawGrid(): void {
    if (this.grid) {
      this.scene.remove(this.grid);
      this.grid.geometry.dispose();
      (this.grid.material as Material).dispose();
    }
    const { gridMajor, grid: lines } = this.colors;
    const grid = new GridHelper(this.across, this.across / GRID_STEP_MM, new Color(gridMajor), new Color(lines));
    // GridHelper lies in XZ; turn it into the XY build plane.
    grid.rotation.x = Math.PI / 2;
    this.grid = grid;
    this.showGrid();
    this.scene.add(grid);
  }

  /** The ground shows unless a plate takes its place, or the parts are apart: some then stand below it. */
  private showGrid(): void {
    if (this.grid) this.grid.visible = !this.plate.shown && this.share === 0;
  }

  /** Redraws the scene in the theme's colours. */
  setColors(colors: SceneColors): void {
    this.colors = colors;
    this.drawGrid();
    for (const material of [this.faces, this.waitingFaces, this.faintFaces, this.asideFaces]) {
      material.color.set(colors.model);
    }
    for (const material of [this.standardFaces, this.waitingStandardFaces]) {
      material.color.set(colors.standardPart);
    }
    for (const material of [this.edges, this.waitingEdges, this.lighterEdges, this.waitingLighterEdges, this.faintEdges, this.asideEdges]) {
      material.color.set(colors.modelEdge);
    }
    this.cut.setColors(colors.cut);
    this.pickedFaces.color.set(colors.picked);
    this.selectedFaces.color.set(colors.picked);
    this.selectedEdges.color.set(colors.picked);
    this.pickedCuts.color.set(colors.picked);
    this.ghost.setColor(colors.ghost);
    this.skeleton.setColors(colors.skeleton, colors.picked, colors.label);
    this.blueprints.setColors(colors.picked, colors.label);
    this.traces.setColors({ line: colors.skeleton, stands_out: colors.picked, wrong: colors.overlap, behind: colors.label });
    this.trails.setColor(colors.skeleton);
    this.clash.setColors(colors.overlap, colors.close, colors.label);
    this.clashFaces.color.set(colors[this.clash.shown?.kind ?? 'close']);
    this.marks.setColors(colors.ink, colors.skeleton, colors.label);
    this.overhang.setColors(colors.overhang);
    this.plate.setColors({
      sheet: colors.plate,
      grid: colors.grid,
      edge: colors.gridMajor,
      zone: colors.zone,
      text: colors.skeleton,
      behind: colors.label,
    });
    this.requestRender();
  }

  /**
   * Looks at all in view from where the camera looks now, close enough that
   * it fills the view.
   */
  fitView(): void {
    this.aim(this.direction());
  }

  /** Where the camera is now. */
  get viewpoint(): Viewpoint {
    const target = this.controls.target.clone();
    return { target, direction: this.direction(), distance: this.camera.position.distanceTo(target) };
  }

  /** Where {@link fitView} would put the camera with the parts of `spreads` all the way apart. */
  viewpointApart(spreads: Spread[]): Viewpoint {
    const [now, share] = [this.spreads, this.share];
    this.setApart(spreads, 1);
    const seen = this.aimed(this.direction());
    this.setApart(now, share);
    return seen;
  }

  /** Puts the camera at `viewpoint`. */
  goTo({ target, direction, distance }: Viewpoint): void {
    this.place(target, direction, distance);
  }

  /** Looks at the part and its whole plate from where the camera looks now. */
  fitPlate(): void {
    this.aim(this.direction(), new Box3(), true);
  }

  /**
   * Looks from a standard view at all in view, and the whole plate where
   * one shows, with the bodies `around` names in the middle, or the middle
   * of all when none of them is in view.
   * The picture depends on what is in view and on the canvas alone, never
   * on where the camera was.
   */
  lookFrom(view: StandardView, around: Iterable<string> = []): void {
    this.aim(directionOf(view), this.boxOf(around), true);
  }

  /**
   * Looks at the bodies `keys` names, of the model and of the ghost, from
   * where the camera looks now, close enough that they fill what is left of
   * the view beside a form that covers `covered` CSS pixels at its left. With
   * none of them in view, the camera stays.
   */
  frameBodies(keys: ReadonlySet<string>, covered = 0): void {
    const box = this.ghost.expand(this.boxOf(keys), keys);
    if (!box.isEmpty()) {
      const { center, radius } = sphereAround(box);
      this.placeBeside(center, this.direction(), radius, { left: covered });
    }
  }

  /** Looks at the box from `min` to `max` from where the camera looks now, whole beside a form that covers `covered` CSS pixels at the left. */
  frameBeside({ min, max }: { min: Vec3; max: Vec3 }, covered: number): void {
    const { center, radius } = sphereAround(new Box3(new Vector3(...min), new Vector3(...max)));
    this.placeBeside(center, this.direction(), radius, { left: covered });
  }

  /** Whether the picture holds all of the bodies `keys` names that are in view, of the model and of the ghost: the picture now, or the one from `at`. */
  holds(keys: ReadonlySet<string>, at?: Viewpoint): boolean {
    const { min, max } = this.ghost.expand(this.boxOf(keys), keys);
    if (min.x > max.x) {
      return true;
    }
    const camera = at ? this.camera.clone() : this.camera;
    if (at) {
      camera.position.copy(at.target).addScaledVector(at.direction, at.distance);
      camera.lookAt(at.target);
    }
    camera.updateMatrixWorld();
    return [min.x, max.x].every((x) =>
      [min.y, max.y].every((y) =>
        [min.z, max.z].every((z) => {
          const corner = new Vector3(x, y, z).project(camera);
          return Math.max(Math.abs(corner.x), Math.abs(corner.y), Math.abs(corner.z)) <= 1;
        }),
      ),
    );
  }

  /** How large the bodies `keys` names show, of the model and of the ghost: 1 as {@link frameBodies} would show them, a half from twice as far away. */
  shareOf(keys: ReadonlySet<string>): number {
    const box = this.ghost.expand(this.boxOf(keys), keys);
    if (box.isEmpty()) return 1;
    const { center, radius } = sphereAround(box);
    return this.distanceFor(radius) / Math.max(this.camera.position.distanceTo(center), 1);
  }

  /** The box around the model's bodies that `keys` names, without the hidden ones, in mm. */
  private boxOf(keys: Iterable<string>): Box3 {
    const box = new Box3();
    for (const key of keys) {
      const drawn = this.hidden.has(key) ? undefined : this.bodies.get(key);
      if (drawn) {
        box.expandByObject(drawn.mesh);
      }
    }
    return box;
  }

  /** The corners of the box around the model's bodies `keys`, also while they are hidden, or `null` with none of them. */
  boxAround(keys: Iterable<string>): { min: Vec3; max: Vec3 } | null {
    const box = new Box3();
    for (const key of keys) {
      const drawn = this.bodies.get(key);
      if (drawn) box.expandByObject(drawn.mesh);
    }
    return box.isEmpty() ? null : { min: box.min.toArray(), max: box.max.toArray() };
  }

  /** The standard view the camera shows, or `null` once the user turned it. Moving and zooming keep it. */
  get view(): StandardView | null {
    return viewOf(this.camera.quaternion);
  }

  /** The way from the model to the viewer, of length 1. */
  get towards(): Vec3 {
    return this.direction().toArray();
  }

  /** The way from what the camera looks at to the camera, of length 1. */
  private direction(): Vector3 {
    const direction = this.camera.position.clone().sub(this.controls.target);
    return direction.lengthSq() === 0 ? directionOf('iso') : direction.normalize();
  }

  /** Looks at all in view from `direction`, with `middle` in the middle unless it is empty; with `plate`, at the plate too. */
  private aim(direction: Vector3, middle: Box3 = new Box3(), plate = false): void {
    this.goTo(this.aimed(direction, middle, plate));
  }

  /** Where the camera is for that. */
  private aimed(direction: Vector3, middle: Box3 = new Box3(), plate = false): Viewpoint {
    const parts = this.box();
    // Without a part in view, the skeleton, a blueprint or the plate is all there is to look at.
    const box = parts.isEmpty() ? this.skeleton.box.union(this.blueprints.box) : parts;
    if (plate || box.isEmpty()) box.union(this.plate.box);
    if (box.isEmpty()) {
      return { target: new Vector3(), direction, distance: HOME_DISTANCE_MM };
    }
    const centre = (middle.isEmpty() ? box : middle).getCenter(new Vector3());
    // The farthest corner of all in view decides how far the camera stays, so none of it is cut off.
    const farthest = new Vector3().subVectors(box.max, centre).max(new Vector3().subVectors(centre, box.min));
    return { target: centre, direction, distance: this.distanceFor(Math.max(farthest.length(), 1)) };
  }

  /** How far the camera stays from a sphere of `radius` that fills the view, in mm. */
  private distanceFor(radius: number, aspect: number = this.camera.aspect): number {
    // The narrower of the two view angles decides the distance.
    const vertical = (this.camera.fov * Math.PI) / 180;
    const horizontal = 2 * Math.atan(Math.tan(vertical / 2) * aspect);
    return (radius * FIT_MARGIN) / Math.sin(Math.min(vertical, horizontal) / 2);
  }

  /**
   * Looks along `direction` at a sphere of `radius` mm around `middle`, whole
   * in what is left of the picture beside what covers `left` CSS pixels at
   * its left and `top` at its top.
   */
  private placeBeside(middle: Vector3, direction: Vector3, radius: number, { left = 0, top = 0 }: { left?: number; top?: number }): void {
    const { clientWidth: wide, clientHeight: high } = this.renderer.domElement;
    // What covers more than half of the picture leaves no room beside it.
    const x = left < wide / 2 ? left : 0;
    const y = top < high / 2 ? top : 0;
    const distance = this.distanceFor(radius, high > 0 ? Math.min(wide - x, high - y) / high : undefined);
    this.place(middle, direction, distance);
    if (x === 0 && y === 0) return;
    this.camera.updateMatrixWorld();
    const mm_per_px = (2 * distance * Math.tan((this.camera.fov * Math.PI) / 360)) / high;
    const along = (axis: number, px: number) => new Vector3().setFromMatrixColumn(this.camera.matrixWorld, axis).multiplyScalar((px / 2) * mm_per_px);
    this.place(middle.clone().add(along(0, -x)).add(along(1, y)), direction, distance);
  }

  /** Puts the camera at `distance` from `target`, along `direction` from it. */
  private place(target: Vector3, direction: Vector3, distance: number): void {
    this.camera.position.copy(target).addScaledVector(direction, distance);
    this.controls.target.copy(target);
    this.placing = true;
    this.controls.update();
    this.placing = false;
    this.requestRender();
  }

  /**
   * Looks at the faces `faces` from where the camera looks now, close
   * enough that they fill the view, as a click on a check's finding asks
   * (F-504). When all of them face away, as an underside does from above,
   * the camera goes to their side. A small face is framed as one of a few
   * millimetres. Where a card covers `card` px of the view at its right,
   * the faces stand in the middle of the rest. Says whether a face was in
   * view to look at.
   */
  frameFaces(faces: FaceAt[], card = 0): boolean {
    const box = new Box3();
    const normals: Vector3[] = [];
    for (const { body, face } of faces) {
      const drawn = this.hidden.has(body) ? undefined : this.bodies.get(body);
      const from = drawn?.parsed.faceStart[face];
      const to = drawn?.parsed.faceStart[face + 1];
      if (!drawn || from === undefined || to === undefined) {
        continue;
      }
      const { positions, triangles } = drawn.parsed;
      const corner = (i: number): Vector3 =>
        new Vector3().fromArray(positions, 3 * triangles[i]!).applyMatrix4(drawn.group.matrixWorld);
      for (let i = from * 3; i < to * 3; i += 3) {
        const [a, b, c] = [corner(i), corner(i + 1), corner(i + 2)];
        box.expandByPoint(a).expandByPoint(b).expandByPoint(c);
        normals.push(b.sub(a).cross(c.sub(a)));
      }
    }
    if (box.isEmpty()) {
      return false;
    }
    const sphere = box.getBoundingSphere(new Sphere());
    const direction = showing(this.direction(), normals);
    const radius = Math.max(sphere.radius, FOCUS_MIN_RADIUS_MM);
    const covered = Math.min(card / Math.max(this.renderer.domElement.clientWidth, 1), CARD_MOST);
    if (covered <= 0) {
      this.place(sphere.center, direction, this.distanceFor(radius));
      return true;
    }
    const { aspect, fov } = this.camera;
    const distance = this.distanceFor(FIX_ROOM * radius, aspect * (1 - covered));
    this.place(sphere.center, direction, distance);
    // The camera moves right until the faces are in the middle of what is free.
    this.camera.updateMatrix();
    const right = new Vector3().setFromMatrixColumn(this.camera.matrix, 0);
    const half = distance * Math.tan((fov * Math.PI) / 360) * aspect;
    this.place(sphere.center.addScaledVector(right, covered * half), direction, distance);
    return true;
  }

  /** Matches the drawing buffer to the canvas's size in CSS pixels. */
  resize(width: number, height: number): void {
    if (width <= 0 || height <= 0) {
      return;
    }
    this.renderer.setPixelRatio(window.devicePixelRatio);
    this.cut.setRatio(window.devicePixelRatio);
    this.renderer.setSize(width, height, false);
    this.camera.aspect = width / height;
    this.camera.updateProjectionMatrix();
    this.skeleton.setScreen(height, this.camera.fov);
    this.blueprints.setScreen(height, this.camera.fov);
    this.traces.setScreen(height, this.camera.fov);
    this.clash.setScreen(height, this.camera.fov);
    this.plate.setScreen(height, this.camera.fov);
    this.marks.setScreen(height, this.camera.fov);
    this.requestRender();
  }

  /**
   * A small picture of `bodies` alone, whatever the view shows of them
   * (ACW-96), or `null` without any. It is drawn beside the view, on the same
   * WebGL context, since a second one would cost more. The GPU draws it on
   * its own time and the page goes on meanwhile: a page that reads a canvas
   * waits until the GPU has caught up, and answers nobody (NF-05).
   */
  async picture(bodies: SceneBody[]): Promise<HTMLCanvasElement | null> {
    if (bodies.length === 0) {
      return null;
    }
    const { scene, camera, dispose } = pictureScene(bodies, this.colors, this.shapes.all);
    const target = pictureTarget();
    try {
      this.renderer.setRenderTarget(target);
      this.renderer.render(scene, camera);
    } finally {
      this.renderer.setRenderTarget(null);
      dispose();
    }
    const pixels = new Uint8Array(PICTURE_WIDTH * PICTURE_HEIGHT * 4);
    try {
      await this.renderer.readRenderTargetPixelsAsync(target, 0, 0, PICTURE_WIDTH, PICTURE_HEIGHT, pixels);
    } finally {
      target.dispose();
    }
    const copy = document.createElement('canvas');
    copy.width = PICTURE_WIDTH;
    copy.height = PICTURE_HEIGHT;
    // Kept off the GPU, so making a file of it does not wait for it either.
    const flat = copy.getContext('2d', { willReadFrequently: true });
    flat?.putImageData(new ImageData(pictureImage(pixels, PICTURE_WIDTH, PICTURE_HEIGHT), PICTURE_WIDTH), 0, 0);
    return flat && copy;
  }

  /** Calls `follow` after each frame that is drawn, until the function it returns is called. */
  followFrames(follow: () => void): () => void {
    this.followers.add(follow);
    return () => this.followers.delete(follow);
  }

  /** Tells what stands over the canvas that a frame was drawn. */
  drew(): void {
    for (const follow of this.followers) follow();
  }

  /** Draws the lines of each body only where they are large enough on the screen to be seen as lines. */
  private showLines(): void {
    this.camera.updateMatrixWorld();
    const pixel = pixelAt(this.renderer.domElement.clientHeight, this.camera.fov);
    const middle = new Vector3();
    for (const { group, mesh, sharp, smooth } of this.bodies.values()) {
      const { center, radius } = mesh.geometry.boundingSphere!;
      // One pixel, in mm, where the body is nearest: it may reach past the camera.
      const mm = pixel * Math.max(middle.copy(center).applyMatrix4(group.matrixWorld).distanceTo(this.camera.position) - radius, 0);
      sharp.lines.visible = sharp.wanted && sharp.reach >= LEAST_SHARP_PX * mm;
      smooth.lines.visible = smooth.wanted && smooth.reach >= LEAST_SMOOTH_PX * mm;
    }
  }

  private readonly restored = (): void => this.requestRender();

  private requestRender(): void {
    if (this.frame !== 0) {
      return;
    }
    this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      this.cutNow();
      this.showLines();
      this.renderer.render(this.scene, this.camera);
      this.drew();
    });
  }

  dispose(): void {
    if (this.frame !== 0) {
      cancelAnimationFrame(this.frame);
      this.frame = 0;
    }
    this.renderer.domElement.removeEventListener('webglcontextrestored', this.restored);
    this.controls.dispose();
    if (this.grid) {
      this.grid.geometry.dispose();
      (this.grid.material as Material).dispose();
    }
    this.setBodies([]);
    this.ghost.dispose();
    this.skeleton.dispose();
    this.blueprints.dispose();
    this.traces.dispose();
    this.clash.dispose();
    this.trails.dispose();
    this.plate.dispose();
    this.marks.dispose();
    this.overhang.dispose();
    this.cut.dispose();
    this.setPicked([]);
    this.setSelected([], []);
    for (const material of [
      this.faces,
      this.waitingFaces,
      this.standardFaces,
      this.waitingStandardFaces,
      this.edges,
      this.waitingEdges,
      this.lighterEdges,
      this.waitingLighterEdges,
      this.pickedFaces,
      this.selectedFaces,
      this.selectedEdges,
      this.faintFaces,
      this.faintEdges,
      this.asideFaces,
      this.asideEdges,
      this.clashFaces,
    ]) {
      material.dispose();
    }
    this.renderer.dispose();
  }
}

/** The two ends of every segment of the edges between two sets of faces of `mesh`. */
function pointsBetween({ edgeFaces, edgeStart, edgePoints }: ParsedMesh, { a, b }: EdgesBetween): Float32Array {
  const points: number[] = [];
  for (let e = 0; e + 1 < edgeStart.length; e += 1) {
    const [f, g] = [edgeFaces[2 * e]!, edgeFaces[2 * e + 1]!];
    if (!((a.includes(f) && b.includes(g)) || (a.includes(g) && b.includes(f)))) {
      continue;
    }
    for (let k = edgeStart[e]!; k + 1 < edgeStart[e + 1]!; k += 1) {
      points.push(...edgePoints.subarray(3 * k, 3 * k + 6));
    }
  }
  return Float32Array.from(points);
}

/**
 * Takes a mark out of the view and frees what it owns. A face's positions
 * are its body's: they are detached first, so freeing the mark leaves the
 * body's on the GPU.
 */
function dropMark(mark: Mark): void {
  mark.removeFromParent();
  if (mark instanceof Mesh && !(mark instanceof LineSegments2)) {
    mark.geometry.deleteAttribute('position');
  }
  mark.geometry.dispose();
}

/**
 * How a face is drawn: see-through in the transparent view or while its
 * part waits for a rebuild, and then it writes no depth, so what lies
 * behind it shows.
 */
export function faceLook(transparent: boolean, waiting: boolean): {
  transparent: boolean;
  opacity: number;
  depthWrite: boolean;
} {
  const opacity = (transparent ? TRANSPARENT_OPACITY : 1) * (waiting ? WAITING_OPACITY : 1);
  return { transparent: opacity < 1, opacity, depthWrite: opacity === 1 };
}

/** How solid each of `bodies` in a row is, when all of them together hide as much as one that is `opacity` solid. */
export function shareOfOne(opacity: number, bodies: number): number {
  return 1 - (1 - opacity) ** (1 / Math.max(bodies, 1));
}

/** The sphere around a box, which the view frames: at least 1 mm large, so that the camera keeps away from a tiny part. */
function sphereAround(box: Box3): { center: Vector3; radius: number } {
  const { center, radius } = box.getBoundingSphere(new Sphere());
  return { center, radius: Math.max(radius, 1) };
}

/** How a line between smoothly joined faces is drawn while it is lighter than a sharp edge. */
export function lighterLook(waiting: boolean): ReturnType<typeof faceLook> {
  return { transparent: true, opacity: faceLook(false, waiting).opacity * LIGHTER_SHARE, depthWrite: false };
}
