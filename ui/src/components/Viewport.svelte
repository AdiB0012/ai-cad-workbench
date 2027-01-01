<script lang="ts">
  import { getContext, onMount, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { CoreState } from '../lib/core-state.svelte';
  import { locale, t } from '../lib/i18n/index.svelte';
  import { partName, readable } from '../lib/names.svelte';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import { checkName, facesNamed } from '../lib/checks';
  import { cutThing, thingsOf } from '../lib/cut-things';
  import { orderDrawing, orderLine, orderShown } from '../lib/assembly-order';
  import { clashDrawing, clashLine, clashShown } from '../lib/collisions';
  import { madeBy } from '../lib/fits';
  import { findingAction, nameLabels, openFindings, ownLabels, ownTitle, signLabels, sizeLabels, type ViewLabel } from '../lib/labels';
  import { OnModel, type Picked as SizedPick } from '../lib/edit/on-model.svelte';
  import { lockedBy } from '../lib/menu/design-bar';
  import { farthest } from '../lib/menu/trace';
  import { versionName } from '../lib/versions';
  import type { Theme, View } from '../lib/view.svelte';
  import { Apart } from '../lib/viewport/apart.svelte';
  import { Aside } from '../lib/viewport/aside.svelte';
  import { placeOf, type SheetDrawing, type SheetImage } from '../lib/viewport/blueprints';
  import { Framing, type Picture } from '../lib/viewport/framing';
  import type { Point } from '../lib/viewport/label-places';
  import { MeshLoader, type LoadedBody } from '../lib/viewport/loader';
  import { measure, refFor, refForEdge, type Line, type Picked } from '../lib/viewport/measure';
  import { parseMesh, SMOOTH_LINES, type ParsedMesh, type SmoothLines } from '../lib/viewport/mesh';
  import { stretched } from '../lib/viewport/stroke';
  import { Cutting } from '../lib/viewport/cutting.svelte';
  import { BOUGHT_KINDS, PART_COLORS } from '../lib/viewport/cut';
  import {
    ViewportScene,
    betweenFaces,
    hasWebGL2,
    type CutLineAt,
    type EdgeAt,
    type EdgesBetween,
    type FaceAt,
    type SceneBody,
    type SceneColors,
    type Viewpoint,
  } from '../lib/viewport/scene';
  import { pictureKey, pictureStands } from '../lib/viewport/picture';
  import { STANDARD_VIEWS, VIEW_KEYS, type StandardView } from '../lib/viewport/views';
  import { NO_MARKS, type Marks } from '../lib/viewport/marks';
  import { DOT_PX, NO_TRACES, type TraceDrawing } from '../lib/viewport/traces';
  import { MAP_COLORS, printWay } from '../lib/viewport/overhang';
  import {
    analyzeGhost,
    analyzeStands,
    ghostOf,
    hiddenKeys,
    pieceStands,
    piecesOf,
    plateGhost,
    plateStands,
    replacedBy,
    sceneBodies,
    standsOf,
    type Ghost,
    type Stand,
  } from '../lib/viewport/stands';
  import type { PieceId, PieceView, SelectTarget, Selected, Sheet, SizeChange, Vec3 } from '../lib/core';
  import { analysedOf, besideBy, overhangLimit, sides, subjectKey, subjectOf, toolNow } from '../lib/analyze';
  import { skeletonMarks } from '../lib/assembly';
  import { aheadOf, balanceThen, reachOf, thingAt } from '../lib/balance';
  import { balanceMarks } from '../lib/viewport/balance-marks';
  import { elsewhere, markedJoint } from '../lib/moving';
  import { wayDrawing, wayLine, wayShown } from '../lib/on-the-way';
  import { selectionLabel } from '../lib/selection-label';
  import { swappable } from '../lib/swap';
  import { splitCard } from '../lib/split-actions';
  import { contactOf, isFlat } from '../lib/joints/contact';
  import { wrongFace, type Piece } from '../lib/joints/pieces';
  import { allPieces, leftOut } from '../lib/pieces';
  import { movePiece } from '../lib/plate-actions';
  import { pickedPiece, pieceKey, samePiece } from '../lib/plates';
  import { boughtPlaced } from '../lib/preview';
  import { askedPrint, partShown, plateOf, plateShown, whyOffPlate } from '../lib/print-prep';
  import { importsOf } from '../lib/references';
  import { pickedParts } from '../lib/visibility';
  import ActionButton from './ActionButton.svelte';
  import AnalyzeBar from './AnalyzeBar.svelte';
  import AssembleBar from './AssembleBar.svelte';
  import BodyOverForm from './BodyOverForm.svelte';
  import DesignBar from './DesignBar.svelte';
  import DesignForm from './DesignForm.svelte';
  import ImportPanel from './ImportPanel.svelte';
  import Measurements from './Measurements.svelte';
  import CutPlanes from './CutPlanes.svelte';
  import CutsForm from './CutsForm.svelte';
  import MirrorForm from './MirrorForm.svelte';
  import SwapForm from './SwapForm.svelte';
  import TracedBodyForm from './TracedBodyForm.svelte';
  import TraceForm from './TraceForm.svelte';
  import ReadyPartForm from './ReadyPartForm.svelte';
  import ShapeForm from './ShapeForm.svelte';
  import Icon from './Icon.svelte';
  import OverhangLegend from './OverhangLegend.svelte';
  import PlateBar from './PlateBar.svelte';
  import PrintBar from './PrintBar.svelte';
  import BatteryHandle from './BatteryHandle.svelte';
  import SectionHandle from './SectionHandle.svelte';
  import SectionPanel from './SectionPanel.svelte';
  import TargetLine from './TargetLine.svelte';
  import ViewLabels from './ViewLabels.svelte';
  import ViewMenu from './ViewMenu.svelte';

  let { theme }: { theme: Theme } = $props();

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');
  const view = getContext<View>('view');
  let host: HTMLDivElement;
  let canvas: HTMLCanvasElement;
  // A class instance: Svelte tracks the reference, not the scene's insides.
  let scene = $state.raw<ViewportScene | null>(null);
  let webgl = $state(true);
  /** What the scene draws, for the status line and for tests. */
  let drawn = $state({ bodies: 0, triangles: 0, standardParts: 0 });
  /** Meshes that did not load, as `[part, why]`. */
  let unloaded = $state<[string, string][]>([]);
  /**
   * The view settings: a cut across the model, see-through bodies, how the
   * lines between smoothly joined faces show, and whether the labels do.
   * They belong to the window, not to the model (AD-01).
   */
  const cutting = new Cutting();
  let transparent = $state(false);
  let smoothLines = $state<SmoothLines>('lighter');
  let labelled = $state(true);
  /** The sizes of what is picked, which a click changes where they stand (F-107). */
  const onModel = new OnModel(core, menu);
  /** Where the last click picked, while the view holds still: a second one there is for the model too, so no size may stand in its way. */
  let clicked = $state.raw<Point | null>(null);
  /** The standard view the camera shows, or `null` once the user turned it (F-109). */
  let shownView = $state<StandardView | null>(null);
  /** Measuring: up to two picked faces or edges, and what the core measured on them (F-109). */
  let measuring = $state(false);
  let picks = $state<{ at: Hit | CutLineAt; picked: Picked & { place: string | null; piece: string | null }; stamp: string }[]>([]);
  /** How many of them the scene draws, for tests. */
  let highlighted = $state(0);
  let lines = $state<Line[]>([]);
  /** The picks changed since the plane of the cut they are on moved, and not by a click. */
  let settling = false;
  /** Counts the measurements asked for, so only the newest answer shows. */
  let asked = 0;
  /** Which button went down where, to tell a click from a turn or a move of the view. */
  let down: { button: number; x: number; y: number } | null = null;

  /**
   * The part whose target the "made for" line shows (F-800): the one
   * selected last, else the picked feature's, and in Print prep the one on
   * the plate; without one, the line shows the project's.
   */
  const shownPart = $derived(partShown(core, view));
  /** The imported model the open form builds a body over. It can go meanwhile, as by an undo, and the form goes with it. */
  const overModel = $derived(menu.over ? importsOf(core, menu.over.part).find(({ id }) => id === menu.over?.feature) : undefined);
  $effect(() => {
    if (menu.bar === 'over' && !overModel && !menu.sending) menu.bar = null;
  });
  /** The part the open form mirrors, with the image it changes. Either can go meanwhile too, or stop to follow. */
  const mirrored = $derived.by(() => {
    const [of, image] = [menu.mirror?.of, menu.mirror?.image].map((id) => core.parts.find((part) => part.id === id) ?? null);
    return of && (menu.mirror?.image == null || image?.follows === of.id) ? { of, image: image ?? null } : null;
  });
  $effect(() => {
    if (menu.bar === 'mirrored' && !mirrored && !menu.sending) menu.bar = null;
  });

  /** The component the open form swaps. It can go meanwhile as well. */
  const swapping = $derived.by(() => {
    const held = core.parts.find((part) => part.id === menu.swap?.part);
    const feature = held && swappable(held).find((one) => one.id === menu.swap?.feature);
    return feature ? { part: held.id, feature } : null;
  });
  $effect(() => {
    if (menu.bar === 'swap' && !swapping && !menu.sending) menu.bar = null;
  });

  /** The blueprint the open form traces a line on, with the line it draws anew. The blueprint can go meanwhile, and the form with it. */
  const tracedOn = $derived(core.imports.blueprints.find(({ id }) => id === menu.trace?.blueprint));
  const redrawn = $derived(menu.trace?.line ? (core.imports.traces.find(({ part, feature }) => part === menu.trace?.line?.part && feature === menu.trace.line.feature) ?? null) : null);
  $effect(() => {
    if (menu.bar === 'trace' && !tracedOn && !menu.sending) menu.bar = null;
  });
  /** The part whose lines the open form lays a body along, while it has some. */
  const bodyPart = $derived(core.imports.traces.find(({ part }) => part === menu.traced)?.part);
  $effect(() => {
    if (menu.bar === 'traced' && !bodyPart && !menu.sending) menu.bar = null;
  });

  /** The part whose cuts the open form moves. It can go meanwhile too, or become a piece itself. */
  const sliced = $derived(core.parts.find(({ id, piece }) => id === menu.cut && !piece) ?? null);
  $effect(() => {
    if (menu.bar === 'cuts' && !sliced && !menu.sending) menu.bar = null;
  });
  /** The box round it, which holds its cuts, once the scene draws it: also while its pieces show in its place. */
  const slicedBox = $derived.by(() => {
    // The scene has other bodies then.
    void drawn;
    const keys = inScene.filter(({ part }) => part === sliced?.id).map(({ key }) => key);
    return menu.bar === 'cuts' && keys.length > 0 ? (scene?.boxAround(keys) ?? null) : null;
  });

  /** How many faces and edges the selection marks in the scene, for tests. */
  let marked = $state(0);
  /** How many elements of the skeleton the scene draws (F-117), for the legend and for tests. */
  let elements = $state(0);

  /** What the scene shows under a canvas point: a face, or an edge by the two faces it lies between. */
  type Hit = FaceAt | EdgeAt;
  /** How long the plane of a cut rests before what was picked on it is measured again, in ms. */
  const SETTLED_MS = 200;

  /** In Print prep, the plate with several parts that shows (F-511), or `null` where the part shows alone. */
  const buildPlate = $derived(plateShown(core, view));
  /** In Print prep, how the part lies on its plate alone (F-506, F-801). */
  const onPlate = $derived(view.mode === 'print' && !buildPlate ? plateOf(core.plates, shownPart?.id) : null);
  /** The piece on the plate that is marked: the one a form points at, else the picked one. */
  const markedPiece = $derived<PieceId | null>(buildPlate ? (view.pointed ?? pickedPiece(core, view, buildPlate)) : null);
  /** The plate the scene draws, with its lengths in words. */
  const drawnPlate = $derived.by(() => {
    const area = buildPlate?.plate ?? onPlate?.plate;
    if (!area) return null;
    const number = new Intl.NumberFormat(locale(), { maximumFractionDigits: 1 });
    const [x, y] = area.size_mm.map((length) => t('prep.length', { length: number.format(length) })) as [string, string];
    return { area, lengths: [x, y] as [string, string] };
  });
  /** Why the plate is empty, where the view does not say it already. */
  const offPlate = $derived(
    view.mode === 'print' && shownPart && !buildPlate
      ? whyOffPlate(onPlate, shownPart.made_for, core.meshes.find((m) => m.part === shownPart.id), core.checks.find((c) => c.part === shownPart.id))
      : null,
  );
  /** The print the fit report beside the model asks about: its holes can be clicked here (F-904). */
  const asking = $derived(view.showsFit ? askedPrint(shownPart) : null);
  /** The print whose report brought the part near last. */
  let framed: number | null = null;

  /** What Analyze mode speaks of (F-600), or `null` in every other mode. */
  const subject = $derived(view.mode === 'analyze' ? subjectOf(core, view) : null);
  /** Its tool that shows. */
  const analyzing = $derived(view.mode === 'analyze' && core.project ? toolNow(core, view) : null);
  /** How far the second of two compared parts moves, to stand beside the first. */
  const beside = $derived.by((): Vec3 | null => {
    const both = sides(core, subject);
    return both && besideBy(...both);
  });

  /** The model's bodies: as modeled, in Assemble mode at the parts' places (F-111), one part on its plate or a plate with several, or what Analyze mode speaks of. */
  const stands = $derived.by(() => {
    if (buildPlate) return pieceStands(core.meshes, buildPlate.pieces);
    if (view.mode === 'print') return plateStands(core.meshes, onPlate);
    if (view.mode === 'analyze') return analyzeStands(subject, core.meshes, core.places, beside);
    return standsOf(view.mode, core.meshes, core.places);
  });
  /** The parts of the project that the user buys, in one text: it changes only when they do. */
  const buys = $derived(core.parts.flatMap(({ id, not_printed }) => (not_printed ? [id] : [])).join(' '));
  /** Whether the view shows the project put together: its parts at their places. */
  const together = $derived(view.mode === 'assemble' || (subject?.kind === 'all' && core.places.length > 0));
  /** Balance shows the project put together, with a change on its way as Assemble mode shows it (F-406). */
  const balancing = $derived(analyzing === 'balance');
  /** Names what the view shows: it is fitted when that changes. */
  const shows = $derived(view.mode === 'analyze' ? `analyze ${subjectKey(subject)}` : view.mode);

  /** The bodies the scene draws of the parts the user did not hide: only they are clicked, measured and marked (F-109). */
  function shownStands(): Stand[] {
    const hidden = hiddenParts();
    return inScene.filter((s) => !hidden.has(s.part));
  }

  const NONE: ReadonlySet<string> = new Set();
  /**
   * The parts the user hid, and those that others show in place of: a split
   * part or its pieces (F-803). The one on the plate shows all the same: it is
   * what Print prep is open for. So do those Analyze mode speaks of by name.
   */
  function hiddenParts(): ReadonlySet<string> {
    if (!hides) return NONE;
    const drawn = new Set([...inScene, ...inGhost].map(({ part }) => part));
    return new Set([...view.hidden, ...leftOut(sceneMode, core.parts, view.inPieces, core.partInView?.id ?? null, drafted, drawn)]);
  }

  /** `shown` without the other pieces of a part of which one is picked: four wheels have one name, and only one is meant (F-511). */
  function meant(shown: Stand[]): Stand[] {
    return shown.filter(({ piece }) => !piece || markedPiece?.part !== piece.part || samePiece(piece, markedPiece));
  }

  /** The part in view whose body in the scene is `key`. */
  function bodyOf(key: string): Stand | undefined {
    return shownStands().find((s) => s.key === key);
  }

  /** `at` as the core takes a click on it (F-110), with the part it shows there. */
  function targetAt(at: Hit): SelectTarget | null {
    const body = bodyOf(at.body);
    if (!body) return null;
    const { handle, part } = body;
    return 'face' in at ? { face: { handle, face: at.face, part } } : { edge: { handle, faces: at.faces, part } };
  }

  /** What a click on the filled cut under the canvas point `x`, `y` selects: the part, or the feature of a bought one (F-109). */
  function cutTarget(x: number, y: number): SelectTarget | null {
    const key = scene?.pickCut(x, y) ?? null;
    const body = key === null ? undefined : bodyOf(key);
    if (!body) return null;
    view.pickedPlace = body.place;
    view.formLast = false;
    return thing(body).target;
  }

  /** The inspector shows the part at the place that was clicked, also when its selection stays the same (F-111). */
  function turnTo(at: Hit): void {
    const body = bodyOf(at.body);
    view.pickedPlace = body?.place ?? null;
    if (body?.piece) view.piece = body.piece;
    view.formLast = false;
  }

  /** Picks a piece on the build plate, which selects its part: what lies there is moved whole (F-511). */
  function pickPiece({ part, copy }: PieceId): void {
    view.plate = buildPlate?.number ?? null;
    view.piece = { part, copy };
    const already = core.selectedRefs.length === 1 && core.selectedRefs[0]!.part === part && core.selectedRefs[0]!.reference === null;
    if (!already) void core.selectTarget({ part: { part } }, false);
  }

  /** Sets the cut's plane to the face under the canvas point `x`, `y`, or to the axis of a round one (F-109). */
  function placeAt(x: number, y: number): void {
    const face = scene?.pickCutLine(x, y) ?? scene?.pick(x, y);
    if (scene && face) cutting.place(scene, scene.shapeAt(face));
  }

  /** Selects the edge or face under the canvas point `x`, `y`; nothing there clears the selection (F-110). */
  function selectAt(x: number, y: number, add: boolean): void {
    clicked = [x, y];
    const at = scene ? (scene.pickCutLine(x, y) ?? scene.pickEdgeOrFace(x, y)) : null;
    const piece = at && bodyOf(at.body)?.piece;
    if (piece) {
      pickPiece(piece);
      return;
    }
    const target = at ? targetAt(at) : cutTarget(x, y);
    const sheet = target ? null : looseSheet(x, y);
    if (at && target) turnTo(at);
    if (target) {
      void core.selectTarget(target, add);
    } else if (sheet !== null) {
      actions.run(`blueprint.edit.${sheet}`);
    } else if (!add && picksSomething) {
      letGo();
    }
  }

  /** Whether something the user can see is picked. In Analyze mode a picked feature is too: its part alone shows. So is one whose sizes show. */
  const picksSomething = $derived(core.selectedRefs.length > 0 || (view.mode === 'analyze' && core.selection !== null) || onModel.sizes.length > 0);

  /** Clears the selection. In Analyze mode all parts show then, so the feature picked in the project tree goes too. Elsewhere only its sizes do: it stays picked there. */
  function letGo(): void {
    if (view.mode === 'analyze') core.dropPick();
    core.latest = 'selection';
    if (core.selectedRefs.length > 0) void core.clearSelection();
  }

  /**
   * Whether `at` is on a component that a part holds, while that part alone is
   * picked as a whole, as right after a ready-made mount was added. The
   * component has entries of its own then, such as the one that swaps it.
   */
  function boughtIn(at: Hit): boolean {
    const body = bodyOf(at.body);
    const [only, more] = core.selectedRefs;
    if (!body || !only || more || only.reference || only.part !== body.part) return false;
    const part = core.parts.find(({ id }) => id === body.part);
    const named = 'face' in at ? (body.faces[at.face] ?? []) : body.faces[at.faces[0]] ?? [];
    return part !== undefined && !part.bought && part.features.some(({ id, kind }) => kind === 'component' && named.some((name) => madeBy(id, name)));
  }

  /** Whether the selection holds `at`, by itself or with its whole part. */
  function isSelected(at: Hit): boolean {
    const part = bodyOf(at.body)?.part;
    if (core.selectedRefs.some((s) => s.kind === 'part' && s.part === part)) {
      return true;
    }
    const { faces, edges } = marks(core.selectedRefs);
    if ('face' in at) {
      return faces.some((f) => f.body === at.body && f.face === at.face);
    }
    const [one, other] = at.faces;
    return edges.some(
      ({ body, a, b }) =>
        body === at.body && ((a.includes(one) && b.includes(other)) || (a.includes(other) && b.includes(one))),
    );
  }

  /**
   * Opens the menu for the edge or face under the pointer (F-120). One that
   * is not selected is selected first; when the core refuses that, the menu
   * stays closed and the refusal shows as for a click.
   */
  async function menuAt(event: PointerEvent): Promise<void> {
    clicked = [event.offsetX, event.offsetY];
    const at = scene?.pickEdgeOrFace(event.offsetX, event.offsetY);
    const { clientX, clientY } = event;
    const target = at && targetAt(at);
    if (target) {
      turnTo(at);
      const ready = isSelected(at) && !boughtIn(at) ? Promise.resolve(true) : core.selectTarget(target, false);
      await menu.showOnce(ready, 'selection', clientX, clientY);
    }
  }

  /** The faces and edges of the parts in view that the selection names, or that its features made, at each place of a part. */
  function marks(selection: Selected[]): { faces: FaceAt[]; edges: EdgesBetween[] } {
    const faces: FaceAt[] = [];
    const edges: EdgesBetween[] = [];
    const shown = meant(shownStands());
    for (const { part, reference } of selection) {
      for (const { key, faces: names } of shown.filter((s) => s.part === part)) {
        const carrying = (name: string) => names.flatMap((own, i) => (own.includes(name) ? [i] : []));
        if (!reference) {
          names.forEach((_, face) => faces.push({ body: key, face }));
        } else if ('feature' in reference) {
          names.forEach((own, face) => {
            if (own.some((name) => madeBy(reference.feature, name))) faces.push({ body: key, face });
          });
        } else if ('face' in reference) {
          for (const face of carrying(reference.face)) faces.push({ body: key, face });
        } else {
          edges.push({ body: key, a: carrying(reference.edge[0]), b: carrying(reference.edge[1]) });
        }
      }
    }
    return { faces, edges };
  }

  /** Whether the view shows `body` turned otherwise than as modeled. */
  const isTurned = ({ pose }: Stand) =>
    pose?.rotation.some((row, i) => row.some((c, j) => Math.abs(c - (i === j ? 1 : 0)) > 1e-9)) ?? false;

  /** How the view shows `body`, for what is measured on it. On its plate a part is turned but has no place to measure it at (F-506). */
  const shownAs = (body: Stand) => ({
    part: body.part,
    place: body.place,
    piece: body.piece ? pieceKey(body.piece) : null,
    unplaced: sceneTogether && body.place === null,
    turned: body.place === null && isTurned(body),
  });

  /** What names the pick `at` on `body`. A line around a cut goes by the face it lies on, with the plane (F-109). */
  function refAt(at: Hit | CutLineAt, body: Stand): Picked['ref'] {
    if (!('face' in at)) return refForEdge(body.faces, at.faces);
    const face = refFor(body.faces, at.face);
    if (!('at' in at)) return face;
    const cut = scene?.planeOf(at, body.place === null);
    return face && cut ? { ...face, cut } : null;
  }

  /** Picks the line around a cut, the edge or the face under the canvas point `x`, `y` to be measured; a third pick starts again. */
  function pickAt(x: number, y: number): void {
    const at = scene?.pickCutLine(x, y) ?? scene?.pickEdgeOrFace(x, y);
    const body = at ? bodyOf(at.body) : null;
    if (!at || !body) {
      return;
    }
    const picked = { ...shownAs(body), ref: refAt(at, body) };
    // Two pieces lie on a plate otherwise than the parts were modeled, so only one of them is measured at a time.
    const again = picks.length >= 2 || picks.some((pick) => pick.picked.piece !== picked.piece);
    picks = [...(again ? [] : picks), { at, picked, stamp: stampOf(body, at) }];
  }

  /** What the values measured at `at` on `body` rest on: the shape of its whole part, where and how that stands in the view, and where the plane of a cut goes through it, which changes too as the parts come apart. */
  function stampOf(body: Stand, at: Hit | CutLineAt): string {
    const cut = 'at' in at ? scene?.planeOf(at, body.place === null) : null;
    const plane = cut && [...cut.at_mm, ...cut.normal_unit].map((c) => c.toFixed(3));
    return JSON.stringify([core.meshes.find((m) => m.part === body.part)?.bodies.map((b) => b.handle), body.pose, shownAs(body), plane]);
  }

  /**
   * The piece the user holds on its plate (F-511): its bodies, the point it
   * was taken hold of, and how far it is from there once it moves.
   */
  let drag: { piece: PieceView; plate: number; keys: ReadonlySet<string>; pointer: number; from: Vec3; by: [number, number] | null } | null = null;
  let dragging = $state(false);

  /**
   * Takes hold of the piece under the pointer. It hears of the pointer before
   * the camera's controls do, which then leave this drag alone. A locked
   * plate and everything beside a piece turn the view as ever.
   */
  function takeHold(event: PointerEvent): void {
    if (event.button !== 0 || !event.isPrimary || !scene || !buildPlate || buildPlate.locked) return;
    if (measuring || joining || cutting.placing || menu.laying?.onpoint) return;
    const held = scene.grab(event.offsetX, event.offsetY);
    const stand = held && bodyOf(held.body);
    const piece = buildPlate.pieces.find((one) => samePiece(one, stand?.piece ?? null));
    if (!held || !piece) return;
    const keys = new Set(shownStands().filter((s) => samePiece(s.piece ?? null, piece)).map((s) => s.key));
    drag = { piece, plate: buildPlate.number, keys, pointer: event.pointerId, from: held.at, by: null };
    scene.turnable = false;
    canvas.setPointerCapture(event.pointerId);
  }

  /** Draws the held piece under the pointer, at the height it was taken hold of, with its middle over the plate. */
  function dragTo(event: PointerEvent): void {
    if (!drag || !scene || event.pointerId !== drag.pointer) return;
    if (!drag.by && down && Math.hypot(event.offsetX - down.x, event.offsetY - down.y) < 4) return;
    const at = scene.levelAt(event.offsetX, event.offsetY, drag.from[2]);
    const size = drawnPlate?.area.size_mm;
    if (!at || !size) return;
    const { from, piece } = drag;
    const along = (i: 0 | 1) => Math.min(size[i], Math.max(0, piece.at_mm[i] + at[i] - from[i])) - piece.at_mm[i];
    drag.by = [along(0), along(1)];
    dragging = true;
    scene.setDragged(drag.keys, [...drag.by, 0]);
  }

  /** Lets the held piece go, and says whether it was moved. The core puts it at the nearest free place, and it is drawn where it was dropped until then. */
  function dropIt(): boolean {
    const held = drag;
    drag = null;
    dragging = false;
    if (scene) scene.turnable = true;
    if (!held?.by) return false;
    const [x, y] = held.piece.at_mm;
    const to: [number, number] = [Math.round((x + held.by[0]) * 10) / 10, Math.round((y + held.by[1]) * 10) / 10];
    const back = () => scene?.setDragged(NONE, null);
    pickPiece(held.piece);
    void movePiece(core, view, held.plate, held.piece, to).then((result) => {
      const now = (result?.measure.placed as { at_mm: [number, number] } | undefined)?.at_mm;
      // Back where it was: nothing in the model changed, so no new picture comes.
      if (!result?.ok || !now || Math.hypot(now[0] - x, now[1] - y) < 1e-6) back();
    });
    return true;
  }

  /** Whether the viewport waits for a click on a piece of a joint (F-507). */
  const joining = $derived(menu.joint !== null && menu.joint.b === null);
  /** Why the last click took no face for the joint. */
  let refusedFace = $state<ReturnType<typeof wrongFace>>(null);

  /** `piece` as the selection holds a face, so the scene marks it. */
  function asSelected({ part, face }: Piece): Selected {
    return { part, kind: 'face', reference: { face } };
  }

  /** Takes the face under the canvas point `x`, `y` as the joint's next piece. */
  function joinAt(x: number, y: number): void {
    const at = scene?.pick(x, y);
    const body = at ? bodyOf(at.body) : null;
    const ref = at && body ? refFor(body.faces, at.face) : null;
    if (!body || !ref) {
      return;
    }
    const piece = { part: body.part, face: ref.face };
    const a = menu.joint?.a ?? null;
    refusedFace = wrongFace(piece, a, core.meshes, isFlat(piece, core.meshes, loadedBodies));
    if (!refusedFace) menu.join(view, a ? { a, b: piece } : { a: piece, b: null });
  }

  // A joint waits for its next piece only while its first one is there,
  // and not beside a measurement. It ends when another dialog takes the
  // picker's place.
  $effect(() => {
    if (!joining) {
      refusedFace = null;
      if (menu.joint && view.dialog !== 'joint') menu.joint = null;
      return;
    }
    measuring = false;
    picks = [];
    const a = menu.joint?.a;
    const there = !a || core.meshes.some((m) => m.part === a.part && m.bodies.some((body) => body.faces.some((names) => names.includes(a.face))));
    if (!there || core.recovery) menu.joint = null;
  });

  /** Where the face or edge that `ref` names is in the body `key`, or `null` when it is not there. */
  function found(ref: Picked['ref'], { key, handle, faces }: Stand): Hit | null {
    const carrying = (name: string) => faces.findIndex((names) => names.includes(name));
    if (!ref) return null;
    if ('face' in ref) {
      const face = carrying(ref.face);
      return face >= 0 ? { body: key, face } : null;
    }
    const [a, b] = [carrying(ref.edge[0]), carrying(ref.edge[1])];
    const edges = core.meshes.flatMap((mesh) => mesh.bodies).find((body) => body.handle === handle)?.edges ?? [];
    return edges.some(([f, g]) => (f === a && g === b) || (f === b && g === a)) ? { body: key, faces: [a, b] } : null;
  }

  /**
   * After the model or what shows of it changed: each pick finds its face
   * or edge again by name in its part's new mesh, at the same place, or is
   * dropped, also with a part the user hid. A line around a cut moves with
   * the plane, and goes with it. The measurements follow.
   */
  function keepPicks(): void {
    if (picks.length === 0) {
      return;
    }
    const shown = shownStands();
    const kept = picks.flatMap(({ at, picked }) => {
      for (const body of shown.filter((s) => s.part === picked.part && s.place === picked.place && shownAs(s).piece === picked.piece)) {
        if ('at' in at) {
          const face = body.key === at.body ? at : found(picked.ref, body);
          const now = face && 'face' in face ? scene?.cutLineAt({ ...face, at: at.at }) : null;
          if (now) return [{ at: now, picked: { ...picked, ...shownAs(body), ref: refAt(now, body) }, stamp: stampOf(body, now) }];
          continue;
        }
        if (body.key === at.body) {
          return [{ at, picked: { ...picked, ...shownAs(body) }, stamp: stampOf(body, at) }];
        }
        const now = found(picked.ref, body);
        if (now) {
          return [{ at: now, picked: { ...picked, ...shownAs(body) }, stamp: stampOf(body, now) }];
        }
      }
      return [];
    });
    if (kept.some((k, i) => k.stamp !== picks[i]?.stamp) || kept.length !== picks.length) {
      // A dragged plane moves many times a second: the kernel is asked once it rests.
      settling = kept.some(({ at }) => 'at' in at);
      picks = kept;
    }
  }

  /**
   * The bodies the scene draws, and those of the ghost. They follow the
   * core's slices once the meshes have loaded, so a hidden part stays
   * hidden meanwhile and a pick waits for its new mesh.
   */
  let inScene: Stand[] = [];
  /** The meshes the model's bodies are drawn from, each as it was modeled. */
  let loadedBodies: LoadedBody[] = [];
  let inGhost: Stand[] = [];
  /** The mode the scene shows, and what of it, whether the parts stand together there and whether hidden ones stay away: all change with its bodies. */
  let sceneMode = view.mode;
  let sceneShows: string = view.mode;
  let sceneTogether = view.mode === 'assemble';
  let hides = view.mode !== 'print';
  /** The parts the scene leaves away now. */
  let leftAway: ReadonlySet<string> = NONE;
  /** What the view was fitted to last. */
  let fittedTo: string = view.mode;

  /**
   * Hides the bodies of the parts the user hid, and their ghosts (F-109),
   * and brings the cut, the picks and the count of what is drawn in line
   * with what shows.
   */
  function followShown(current: ViewportScene, moved = false): void {
    const hidden = hiddenParts();
    leftAway = hidden;
    current.setHidden(hiddenKeys(inScene, hidden), hiddenKeys(inGhost, hidden));
    current.setGround(sceneTogether);
    drawn = current.drawn;
    ghosted = current.ghosted;
    cutting.follow(current, moved);
    current.setSection(cutting.section);
    keepPicks();
    if (drawn.bodies === 0) {
      measuring = false;
      picks = [];
    }
  }

  /** The exploded view (F-109): the parts apart, each along the way it comes off. */
  const apart = new Apart(() => {
    if (scene) followShown(scene);
  });
  /** How far the parts are apart, as the tests read it: on the way "1.00" only at its end, not a few frames before. */
  const apartNow = $derived(apart.spreads ? (apart.share < 1 ? Math.min(apart.share, 0.99) : 1).toFixed(2) : undefined);
  // Another project is framed by itself: neither its parts nor the camera go on where the last one was left.
  $effect(() => {
    void folder;
    const current = scene;
    untrack(() => {
      view.clash = null;
      if (current) apart.drop(current);
    });
  });
  $effect(() => {
    // Hidden parts, and others in their place, change what comes apart.
    void drawn;
    const current = scene;
    const share = view.apart;
    // Another mode, a change that waits for the user and a collision show the parts where they stand at once.
    const atOnce = view.mode !== 'assemble' || drafted !== null || view.clash !== null;
    if (!current) return;
    untrack(() => {
      if (share === null) apart.close(current, atOnce);
      else apart.open(current, share, piecesOf(shownStands()), loadedBodies);
    });
  });
  $effect(() => {
    void apart.share;
    void apart.spreads;
    const current = scene;
    if (!current) return;
    untrack(() => {
      apart.step(current);
      cutting.follow(current, false);
      // The parts move through the plane, which cuts them elsewhere then.
      keepPicks();
    });
  });

  /**
   * The collision the view shows (F-112), what cannot be put in, or what two
   * parts do on the way. It ends with the parts apart, in another mode, with
   * a change that waits, and once the core looked at the parts again and does
   * not find it any more. While the core is still at it, it comes back when it
   * is found again.
   */
  const clash = $derived(clashShown(core, view));
  const unreached = $derived(orderShown(core, view));
  /** What two parts do while the joints move (F-113). An edit may move where they meet, and the parts go along. */
  const onWay = $derived(wayShown(core, view));
  $effect(() => {
    const asked = onWay?.asked;
    if (asked && JSON.stringify(asked) !== JSON.stringify(untrack(() => view.moved))) view.moved = asked;
  });
  $effect(() => {
    if (view.clash === null) return;
    const shows = clash !== null || unreached !== null || onWay !== null;
    const gone = !shows && [core.collisions, core.assemblyOrder, core.onTheWay].every(({ state }) => state !== 'checking');
    if (gone || view.mode !== 'assemble' || drafted !== null || view.apart !== null) view.clash = null;
  });
  /** The mesh of what its two things share, by handle: `null` when it could not be read. */
  let shared = $state.raw<{ handle: string; mesh: ParsedMesh | null } | null>(null);
  const sharedHandle = $derived(clash && clash.kind !== 'close' ? (clash.shape?.mesh ?? null) : null);
  $effect(() => {
    const handle = sharedHandle;
    if (handle === null) return;
    let wanted = true;
    const take = (mesh: ParsedMesh | null) => {
      if (wanted) shared = { handle, mesh };
    };
    core.loadMesh(handle).then(parseMesh).then(take, () => take(null));
    return () => (wanted = false);
  });
  /** What the view marks of it, for tests. */
  let clashing = $state<ViewportScene['clashing']>(null);
  /** The line over the view that says what it shows. */
  let clashCard = $state<HTMLElement>();
  /** The collision the camera went to last: it goes there once, and the view is the user's again. */
  let looked: string | null = null;
  $effect(() => {
    void drawn;
    const current = scene;
    const [found, stuck, way] = [clash, unreached, onWay];
    const mesh = shared?.handle === sharedHandle ? (shared?.mesh ?? null) : null;
    if (!current) return;
    untrack(() => {
      if (view.clash === null) looked = null;
      // The mode's own bodies come once their meshes are there.
      const drawing = found ? clashDrawing(found, shownStands(), mesh) : stuck ? orderDrawing(stuck, shownStands()) : way && wayDrawing(way, shownStands());
      current.setClash(sceneMode === 'assemble' ? drawing : null);
      clashing = current.clashing;
      if (clashing && clashing.things > 0 && looked !== view.clash) {
        looked = view.clash;
        // Below the line that says what it is: a key is stopped at the top of what shows.
        current.frameClash(clashCard && canvas ? clashCard.getBoundingClientRect().bottom - canvas.getBoundingClientRect().top : 0);
        framing.move();
      }
    });
  });

  /** A part before and after a change shows whole once both are there: the ghost of the second has a loader of its own. */
  function fitCompared(current: ViewportScene): void {
    if (!sceneShows.startsWith('analyze change:')) {
      fittedTo = sceneShows;
    } else if (sceneShows !== fittedTo && inScene.length > 0 && inGhost.length > 0) {
      fittedTo = sceneShows;
      current.fitView();
      framing.fitted();
    }
  }

  /** Looks from `standard` at all in view, with the selected parts in the middle (F-109), or at the whole plate. */
  function look(current: ViewportScene, standard: StandardView): void {
    const picked = sceneMode === 'print' ? [] : pickedParts(core);
    current.lookFrom(standard, shownStands().filter((s) => picked.includes(s.part)).map((s) => s.key));
    framing.move();
  }

  /** Says when the view frames a part by itself: when its shape shows for the first time (F-109). */
  const framing = new Framing((part) => {
    const waiting = drafted?.parts.find((p) => p.part === part)?.fields.find(({ field }) => field === 'mirrored.of')?.after;
    const of = waiting ?? core.parts.find((p) => p.id === part)?.follows;
    return typeof of === 'string' ? [of] : [];
  });
  /** The bodies that stand aside for what is new. */
  const aside = new Aside();
  /** The project the scene shows. */
  let shownFolder: string | null = null;
  const folder = $derived(core.project?.folder ?? null);

  /** The bodies in the scene, of the model and of the ghost, of the parts `parts`. */
  const keysOf = (parts: string[]) => new Set([...inScene, ...inGhost].filter((s) => parts.includes(s.part)).map((s) => s.key));

  /** The saved parts the picture holds whole, asked before a change of what shows. While the parts are apart, the exploded view moves the camera itself. */
  function heldBy(current: ViewportScene): string[] {
    if (sceneMode === 'print' || apart.spreads !== null) return [];
    const shown = [...new Set(shownStands().map((s) => s.part))];
    return shown.filter((part) => current.holds(keysOf([part])));
  }

  /** Where the view was before it first moved for the change under way. Any other move of the camera ends it. */
  let before: { at: Viewpoint; users: boolean } | null = null;

  /** The parts of `bodies` that the view may move for: a piece of a part fills the room of that one (F-803). */
  function framedAlone(bodies: { part: string }[]): string[] {
    const pieces = allPieces(core.parts, drafted);
    return bodies.map(({ part }) => part).filter((part) => !pieces.has(part));
  }

  /** Frames the parts `which` picks, given what the picture shows of some parts. In Print prep the plate is what shows, not the parts. */
  function frame(current: ViewportScene, which: (picture: Picture) => string[]): void {
    const plated = sceneMode === 'print';
    const was = before;
    const now = was ?? { at: current.viewpoint, users: framing.users };
    const parts = which({ whole: (some) => plated || current.holds(keysOf(some)), share: (some) => (plated ? 1 : current.shareOf(keysOf(some))) });
    if (plated) return;
    if (was && framing.returns((some) => current.holds(keysOf(some), was.at))) {
      current.goTo(was.at);
      framing.returned(was.users);
      return;
    }
    if (parts.length === 0) return;
    // The user compares a body with the lines of a drawing, and clicks its sections there.
    current.frameBodies(keysOf(parts), menu.bar === 'traced' ? coveredByForm() : 0);
    if (trying !== null) before = now;
  }

  /** What may show a ghost now, by a name of its own: a change that waits for Accept, a form of the tool bar, a size on the model, or what Balance moves. */
  const trying = $derived(
    core.pendingChange !== null
      ? 'change'
      : menu.bar !== null
        ? `${menu.bar} ${menu.opened}`
        : onModel.active !== null
          ? `size ${onModel.active}`
          : balancing && menu.draft !== null
            ? 'balance'
            : null,
  );
  /** What it was last, and the model's revision when that began. */
  let tried: { name: string | null; revision: number | null } = { name: null, revision: null };
  /** The model's revision that the change kept last made, while the user looks at what it is about in Design mode. */
  let keptAt: number | null = null;
  // After Reject and Cancel the view goes back to where it was, unless the
  // user moved it meanwhile. After Accept and Add the model has a new
  // revision, and the view stays at what the change made. This comes before
  // the next form begins, whose own framing starts from there.
  $effect.pre(() => {
    const name = trying;
    const current = scene;
    untrack(() => {
      if (name === tried.name) return;
      const revision = core.project?.revision ?? null;
      const ended = tried.name !== null;
      const kept = ended && tried.revision !== revision;
      if (ended) {
        const stays = kept && sceneMode === 'design';
        aside.over(stays);
        keptAt = stays ? revision : null;
      }
      tried = { name, revision };
      // The meshes of what was made are still on their way: the view may have to come closer to them.
      if (kept && name === null) return;
      const was = before;
      before = null;
      if (!ended || kept || !was || !current) return;
      current.goTo(was.at);
      framing.undone(was.users);
    });
  });

  // What the user did with the view counts from the start of whatever may
  // show a new part: a build, a form of the tool bar, a previewed fix, an
  // optimization from its click on.
  const buildOf = $derived(core.chat.plans.find((plan) => plan.state === 'building')?.reply ?? null);
  const previewedFix = $derived(core.fixes?.previewing ?? null);
  const optimizing = $derived(core.optimize !== null);
  $effect.pre(() => {
    if (buildOf !== null) framing.begin();
  });
  $effect.pre(() => {
    // An open form that is asked for again starts anew, such as for another part.
    void menu.opened;
    if (menu.bar !== null) framing.begin();
  });
  $effect.pre(() => {
    if (previewedFix !== null || optimizing) framing.begin();
  });
  $effect.pre(() => {
    // The forms of the right-click menu and of Assemble mode.
    if (menu.form !== null || view.layoutForm !== null) framing.begin();
  });
  $effect.pre(() => {
    if (onModel.active !== null) framing.begin();
  });
  // An edit in a list, an undo and a redo have no such start. What a build,
  // a form or a preview did to the model counts from theirs.
  const underWay = $derived(
    buildOf !== null || core.pendingChange !== null || previewedFix !== null || menu.bar !== null || menu.form !== null || view.layoutForm !== null || onModel.active !== null,
  );
  let wasUnderWay = false;
  $effect.pre(() => {
    void core.project?.revision;
    if (!underWay && !wasUnderWay) {
      framing.edited();
      before = null;
    }
    wasUnderWay = underWay;
  });

  /**
   * The ghost's meshes have a loader of their own, as each loader keeps one
   * view and the one before. After Accept the model takes them from it.
   */
  const ghostLoader = new MeshLoader((handle) => core.loadMesh(handle));
  const loader = new MeshLoader((handle) => core.loadMesh(handle), ghostLoader);
  /** How many bodies the ghost of a waiting change draws (F-205), for the legend and for tests. */
  let ghosted = $state(0);
  /** Ghost meshes that did not load, as `[part, why]`. */
  let ghostUnloaded = $state<[string, string][]>([]);
  /** What the cut of a body belongs to, in its name and its colour (F-109). */
  const thing = (stand: Stand) => cutThing(stand, core.parts, core.meshes, core.bought, core.imports.files, mapLimit !== null);
  $effect(() => {
    scene?.setPaints(new Map(stands.map((stand) => [stand.key, thing(stand).paint])));
  });
  /** What the plane goes through, each thing once. */
  const cutThings = $derived.by(() => {
    const through = new Set(cutting.through);
    return thingsOf(stands.filter((stand) => through.has(stand.key)), thing);
  });

  /** What the ghost shows: the change that waits in the core, or what the open shape form would make (F-107). */
  const drafted = $derived(core.pendingChange ?? menu.draft);
  /** The parts a waiting change adds, alters or removes: the saved model's bodies of them show see-through. */
  const replacedParts = $derived(
    new Set([...(drafted?.parts.map((p) => p.part) ?? []), ...(drafted?.meshes.map((m) => m.part) ?? [])]),
  );
  /** The saved model's bodies that a waiting change replaces. Analyze mode shows the saved model, and a part before a change beside the same after it. */
  const replaced = $derived(view.mode === 'analyze' && !balancing ? [] : replacedBy(stands, replacedParts, view.mode === 'assemble' || balancing ? (drafted?.places ?? []) : []));

  // Another mode stands the parts elsewhere, and another project has others.
  $effect.pre(() => {
    void [view.mode, folder];
    untrack(() => aside.clear());
  });
  /** The parts the user picked last, by their names in a row. */
  const pickedOf = $derived((core.latest === 'feature' && core.selection ? [core.selection.part] : pickedParts(core)).join(' '));
  $effect.pre(() => {
    // A pick of what is selected already counts as well.
    void core.pickedLast;
    const parts = pickedOf.split(' ').filter((part) => part !== '');
    // What a form takes is no sign that the user looks elsewhere.
    untrack(() => {
      if (trying !== null) return;
      aside.pick(parts);
      if (scene) settleAside(scene);
    });
  });
  const settleAside = (current: ViewportScene) => aside.settle((key) => current.holds(new Set([key])));
  /** The bodies that stand aside now: while a ghost shows, or a part of the model for which they do. */
  const standing = $derived(
    drafted !== null || core.meshes.some((m) => aside.parts.has(m.part) && !view.hidden.has(m.part) && (m.state === 'building' || m.bodies.length > 0)) ? aside.bodies : NONE,
  );
  /** The mode the ghost in the scene was put there for. Its parts and the model's come by themselves after a switch. */
  let ghostMode: typeof sceneMode | null = null;
  /** Print prep and Analyze mode show the parts a change is about alone. */
  const besideOthers = (mode: string) => mode === 'design' || mode === 'assemble';

  /**
   * Takes the bodies aside that hide a part of the ghost from where the view
   * looks now (F-205). Without a ghost they are those that hide a part the
   * model shows for the first time, in Design mode: there it lies among the
   * others, and not where it belongs. So do the parts of a change that was
   * kept just now, whose ghost may have shown another size than they got, and
   * one that the search or a finding brings near, which `made` names too.
   */
  function stepAside(current: ViewportScene, made: string[] = []): void {
    if (sceneMode !== view.mode) return;
    const hidden = hiddenParts();
    const waits = drafted !== null;
    if (waits ? !besideOthers(sceneMode) || ghostMode !== sceneMode : sceneMode !== 'design') return;
    const kept = keptAt !== null && keptAt === (core.project?.revision ?? null) && !aside.left ? [...aside.parts] : [];
    const shown = waits ? inGhost : inScene.filter((s) => made.includes(s.part) || kept.includes(s.part));
    const parts = [...new Set(shown.map((s) => s.part))].filter((part) => !hidden.has(part));
    if (parts.length === 0) return;
    aside.show(parts);
    const through = new Set([...replaced, ...aside.bodies]);
    aside.hide(parts.flatMap((part) => current.hiding(new Set(shown.filter((s) => s.part === part).map((s) => s.key)), through)));
    if (!waits) aside.over(true);
  }

  /** The parts the view speaks of: in Print prep those on the plate. */
  const spokenOf = $derived(
    buildPlate
      ? core.meshes.filter((m) => buildPlate.pieces.some(({ part }) => part === m.part))
      : view.mode === 'print'
        ? core.meshes.filter((m) => m.part === shownPart?.id)
        : core.meshes,
  );
  /** Parts that wait for a rebuild, and parts or bodies the view cannot show, with why. */
  const waiting = $derived(spokenOf.filter((m) => m.state === 'building').length);
  /** Parts of the ghost that wait for a rebuild: the ghost draws them fainter, as their mesh may be out of date. */
  const ghostWaiting = $derived((drafted?.meshes ?? []).filter((m) => m.state === 'building').length);
  const notShown = $derived<[string, string][]>([
    ...spokenOf.filter((m) => m.error !== null).map((m): [string, string] => [m.part, m.error ?? '']),
    ...unloaded.filter(([part]) => spokenOf.some((m) => m.part === part)),
  ]);
  /** The parts that others show in place of now. */
  const standIns = $derived(leftOut(view.mode, core.parts, view.inPieces, core.partInView?.id ?? null, drafted));
  const hiddenCount = $derived(view.mode === 'print' ? 0 : [...view.hidden].filter((part) => !standIns.has(part)).length);
  /** Parts that do not rebuild, as after opening a project: the core looks for their fixes on request (F-214). */
  const broken = $derived(new Set(core.meshes.filter((m) => m.state === 'failed').map((m) => m.part)));
  $effect.pre(() => {
    const removes = [...broken].map((part) =>
      actions.register({
        id: `fix.search.${part}`,
        label: () => 'fix.search',
        title: () => 'fix.searchTitle',
        params: () => ({ part: partName(part) }),
        // While a change waits as a preview, the search has no model of its own.
        enabled: () => core.pendingChange === null && core.chat.turn === null,
        run: () => void core.searchFixes(part),
      }),
    );
    return () => removes.forEach((remove) => remove());
  });
  /** Parts of the ghost the view cannot show, with why. */
  const ghostNotShown = $derived<[string, string][]>([
    ...(drafted?.meshes ?? [])
      .filter((m) => m.error !== null)
      .map((m): [string, string] => [m.part, m.error ?? '']),
    ...ghostUnloaded,
  ]);

  function colors(): SceneColors {
    const style = getComputedStyle(host);
    return {
      grid: style.getPropertyValue('--grid').trim() || '#D9D9DE',
      gridMajor: style.getPropertyValue('--edge').trim() || '#8A8A93',
      model: style.getPropertyValue('--model').trim() || '#B8BCC6',
      standardPart: style.getPropertyValue('--standard-part').trim() || '#7C8494',
      modelEdge: style.getPropertyValue('--model-edge').trim() || '#3A3D45',
      cut: {
        parts: Array.from({ length: PART_COLORS }, (_, i) => style.getPropertyValue(`--cut-${i}`).trim() || '#12A594'),
        bought: Object.fromEntries(BOUGHT_KINDS.map((kind) => [kind, style.getPropertyValue(`--cut-${kind}`).trim() || '#828B99'])) as SceneColors['cut']['bought'],
        plain: style.getPropertyValue('--cut-plain').trim() || '#A4A9B3',
        ghost: style.getPropertyValue('--accent').trim() || '#2563EB',
        line: style.getPropertyValue('--cut-line').trim() || '#2A2C33',
        frame: style.getPropertyValue('--accent').trim() || '#2563EB',
      },
      picked: style.getPropertyValue('--accent').trim() || '#2563EB',
      ghost: style.getPropertyValue('--accent').trim() || '#2563EB',
      skeleton: style.getPropertyValue('--muted').trim() || '#62626B',
      label: style.getPropertyValue('--panel').trim() || '#FFFFFF',
      plate: style.getPropertyValue('--panel').trim() || '#FFFFFF',
      zone: style.getPropertyValue('--bad').trim() || '#DC2626',
      overlap: style.getPropertyValue('--bad').trim() || '#DC2626',
      close: style.getPropertyValue('--warn').trim() || '#D97706',
      ink: style.getPropertyValue('--text').trim() || '#18181B',
      overhang: Array.from({ length: MAP_COLORS }, (_, i) => style.getPropertyValue(`--overhang-${i}`).trim() || '#808080'),
    };
  }

  /** How long the model stays as it is before its picture is drawn. */
  const PICTURE_WAIT_MS = 1000;

  /** Names the model whose picture the core took last, and those being drawn (`pictureKey`). */
  let pictured = '';
  const picturing = new Set<string>();

  /**
   * Draws `bodies`, which `key` names, as the picture of the project in
   * `folder`, and hands it to the core. Without it the list still works.
   */
  async function keepPicture(current: ViewportScene, bodies: SceneBody[], folder: string, key: string): Promise<void> {
    picturing.add(key);
    try {
      const canvas = await current.picture(bodies);
      const png = await new Promise<Blob | null>((resolve) => (canvas ? canvas.toBlob(resolve) : resolve(null)));
      if (png) await core.keepPicture(folder, await base64Of(png));
      // The core takes a picture of the open project alone: one that came
      // too late is drawn again when the project is next open.
      if (core.project?.folder === folder) pictured = key;
    } catch (err) {
      // Such as when the graphics driver was reset meanwhile.
      console.error('the picture of the project could not be drawn:', err);
    } finally {
      picturing.delete(key);
    }
  }

  /** The bytes of `blob` in base64. */
  async function base64Of(blob: Blob): Promise<string> {
    const bytes = new Uint8Array(await blob.arrayBuffer());
    let text = '';
    for (const byte of bytes) text += String.fromCharCode(byte);
    return btoa(text);
  }

  /** Calls `changed` whenever the device pixel ratio changes. */
  function watchPixelRatio(changed: () => void): () => void {
    let query: MediaQueryList | null = null;
    const listen = () => {
      query = matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
      query.addEventListener('change', onChange, { once: true });
    };
    const onChange = () => {
      changed();
      listen();
    };
    listen();
    return () => query?.removeEventListener('change', onChange);
  }

  onMount(() => {
    if (!hasWebGL2()) {
      webgl = false;
      return;
    }
    const current = new ViewportScene(canvas, colors());
    scene = current;
    menu.touching = (start) => contactOf(start, core.meshes, loadedBodies);
    menu.turned = (part) => inScene.some((s) => s.part === part && isTurned(s));
    menu.flat = (piece) => isFlat(piece, core.meshes, loadedBodies);
    shownView = current.view;
    current.oncut = (bodies) => (cutting.through = bodies);
    current.onmove = (byUser) => {
      clicked = null;
      shownView = current.view;
      before = null;
      settleAside(current);
      if (byUser) {
        framing.move();
        apart.moved();
      }
    };
    // Browser tests click on faces where the scene shows them.
    if (window.__acwMockCore) {
      window.__acwScene = current;
    }
    const unregister = [
      actions.register({
        id: 'viewport.fit',
        label: () => 'viewport.fit',
        shortcut: 'F',
        run: () => {
          current.fitView();
          framing.fitted();
        },
      }),
      ...STANDARD_VIEWS.map((standard) =>
        actions.register({
          id: `viewport.view.${standard}`,
          label: () => 'viewport.view',
          params: () => ({ view: t(`viewport.view.${standard}`) }),
          shortcut: VIEW_KEYS[standard],
          onPicked: true,
          pressed: () => shownView === standard,
          run: () => look(current, standard),
        }),
      ),
      ...SMOOTH_LINES.map((how) =>
        actions.register({
          id: `viewport.smooth.${how}`,
          label: () => 'viewport.smoothLines',
          params: () => ({ how: t(`viewport.smooth.${how}`) }),
          pressed: () => smoothLines === how,
          run: () => (smoothLines = how),
        }),
      ),
      actions.register({
        id: 'viewport.section',
        label: () => 'viewport.section',
        shortcut: 'S',
        enabled: () => drawn.bodies > 0,
        pressed: () => cutting.section !== null,
        run: () => (cutting.section ? cutting.close() : cutting.across(current, 'z')),
      }),
      actions.register({
        id: 'section.place',
        label: () => 'viewport.sectionPlace',
        title: () => 'viewport.sectionPlaceTitle',
        enabled: () => cutting.section !== null,
        pressed: () => cutting.placing,
        run: () => {
          cutting.placing = !cutting.placing;
          cutting.refused = false;
        },
      }),
      actions.register({
        id: 'section.flip',
        label: () => 'viewport.sectionFlip',
        title: () => 'viewport.sectionFlipTitle',
        enabled: () => cutting.section !== null,
        run: () => cutting.flip(),
      }),
      actions.register({
        id: 'viewport.select',
        label: () => 'viewport.select',
        shortcut: 'V',
        pressed: () => !measuring,
        run: () => {
          measuring = false;
          cutting.placing = false;
          picks = [];
        },
      }),
      actions.register({
        id: 'selection.clear',
        label: () => 'selection.clear',
        shortcut: 'Escape',
        // Only a selection the user can see is cleared; otherwise Escape
        // goes on, so nothing hidden changes.
        // The key first ends what waits for a click, the cut's plane and then a joint, and a size that is typed or dragged.
        enabled: () => cutting.placing || joining || onModel.active !== null || (!measuring && picksSomething),
        passWhenDisabled: true,
        run: () => {
          if (cutting.placing) cutting.placing = false;
          else if (joining) menu.joint = null;
          else if (onModel.active !== null) onModel.leave();
          else letGo();
        },
      }),
      actions.register({
        id: 'joint.cancel',
        label: () => 'form.cancel',
        title: () => 'joint.cancel',
        palette: false,
        run: () => (menu.joint = null),
      }),
      actions.register({
        id: 'measure.clear',
        label: () => 'viewport.measureClear',
        title: () => 'viewport.measureClearTitle',
        enabled: () => measuring && picks.length > 0,
        run: () => {
          picks = [];
        },
      }),
      actions.register({
        id: 'viewport.measure',
        label: () => 'viewport.measure',
        shortcut: 'M',
        enabled: () => drawn.bodies > 0,
        pressed: () => measuring,
        run: () => {
          measuring = !measuring;
          picks = [];
          menu.joint = null;
        },
      }),
      actions.register({
        id: 'viewport.labels',
        label: () => 'viewport.labels',
        title: () => 'viewport.labelsTitle',
        shortcut: 'L',
        pressed: () => labelled,
        run: () => (labelled = !labelled),
      }),
      actions.register({
        id: 'viewport.transparency',
        label: () => 'viewport.transparency',
        shortcut: 'T',
        pressed: () => transparent,
        run: () => (transparent = !transparent),
      }),
    ];
    const observer = new ResizeObserver(([entry]) => {
      if (entry) {
        const held = heldBy(current);
        current.resize(entry.contentRect.width, entry.contentRect.height);
        // Such as when the assistant's panel opens beside a preview.
        frame(current, (picture) => framing.resized(picture, held));
      }
    });
    observer.observe(canvas);
    // Moving the window to a screen with another scale changes the pixel
    // ratio but not the CSS size, so the resize observer stays silent.
    const stopDpr = watchPixelRatio(() => current.resize(canvas.clientWidth, canvas.clientHeight));
    return () => {
      stopDpr();
      observer.disconnect();
      unregister.forEach((remove) => remove());
      current.dispose();
      scene = null;
      menu.touching = null;
      menu.turned = null;
      menu.flat = null;
      loader.clear();
      ghostLoader.clear();
    };
  });

  // The scene follows the core's meshes slice, in Assemble mode where the
  // parts stand (F-111), and in Print prep the plate and how the part lies
  // on it (F-506).
  $effect(() => {
    const current = scene;
    const [now, mode, plate, asks, project] = [stands, view.mode, drawnPlate, asking?.id ?? null, folder];
    const [showing, stood, hiding] = [shows, together, view.mode === 'analyze' ? subject?.kind === 'all' : view.mode !== 'print'];
    const building = core.meshes.some((m) => m.state === 'building');
    const bought = new Set(buys.split(' '));
    if (!current) {
      return;
    }
    void loader.view(core.meshes).then((loaded) => {
      // A newer view, or a scene taken down, makes this one stale.
      if (!loaded || scene !== current) {
        return;
      }
      // A plate shows whole when it comes into view, and the camera stays
      // when another part lies on it. A fit report brings the part near, so
      // that its holes can be clicked (F-904).
      const appears = plate !== null && !current.plated;
      const goes = plate === null && current.plated;
      const reports = asks !== null && asks !== framed;
      framed = asks;
      const opens = project !== shownFolder;
      shownFolder = project;
      if (opens) framing.open();
      const held = opens ? [] : heldBy(current);
      // A component that is put in a place on the skeleton: the user looks at the whole there.
      const placed = mode === 'assemble' ? core.parts.filter((part) => part.bought && core.places.some((place) => place.place === part.id)).map((part) => part.id) : [];
      current.setPlate(plate);
      // A piece that was dropped is drawn where the core put it from here on.
      if (drag === null) current.setDragged(NONE, null);
      current.setBodies(sceneBodies(now, loaded.bodies, bought));
      loadedBodies = loaded.bodies;
      inScene = now;
      const switched = showing !== sceneShows;
      sceneMode = mode;
      sceneShows = showing;
      sceneTogether = stood;
      hides = hiding;
      unloaded = loaded.failed;
      followShown(current, switched || mode === 'print');
      // Another project starts from the standard corner, wherever the last
      // one was looked at. One part and a whole assembly differ in size: the
      // view fits the new mode's.
      if (opens) {
        current.lookFrom('iso');
      } else if (reports || (!appears && (switched || goes))) {
        current.fitView();
        framing.fitted();
      } else if (appears) current.fitPlate();
      fitCompared(current);
      frame(current, (picture) => framing.showModel(framedAlone(loaded.bodies), building, picture, held, placed));
      stepAside(current, framing.fresh);
    });
  });

  // ACW-96: the list of recent projects shows a small picture of each model.
  // It is drawn when the model has not changed for a moment, so an edit in
  // steps draws one, and it shows the whole model, whatever the view hides.
  // It also waits for a reply that streams: nobody waits for the picture, and
  // on a slow graphics card it would hold up the Stop button (F-309, NF-05).
  const replying = $derived(core.chat.turn !== null);
  $effect(() => {
    const current = scene;
    const folder = core.project?.folder;
    const pieces = new Set(core.parts.flatMap(({ id, piece }) => (piece ? [id] : [])));
    const bodies = pictureStands(core.meshes.filter(({ part }) => !pieces.has(part)), core.places);
    // The meshes load after the core named them, some later than that moment.
    void drawn;
    if (!current || folder === undefined || bodies === null || bodies.length === 0 || replying) {
      return;
    }
    const key = pictureKey(folder, bodies);
    const kept = core.recent.items.some((item) => item.folder === folder && item.picture !== null);
    // A slow graphics card may take longer than the wait below.
    if (picturing.has(key) || (key === pictured && kept)) {
      return;
    }
    const later = setTimeout(() => {
      const loaded = sceneBodies(bodies, loadedBodies);
      // A mesh that did not load would be missing in the picture.
      if (loaded.length < bodies.length) {
        return;
      }
      void keepPicture(current, loaded, folder, key);
    }, PICTURE_WAIT_MS);
    return () => clearTimeout(later);
  });

  // The user hid a part or shows it again. New meshes are followed above,
  // once the scene has them. Most clicks hide nothing: what hangs on the
  // bodies in view then stays as it is, which counts with a whole car (NF-05).
  $effect(() => {
    void [[...view.hidden], standIns];
    const current = scene;
    if (!current) return;
    untrack(() => {
      const hidden = hiddenParts();
      if (hidden.size === leftAway.size && [...hidden].every((part) => leftAway.has(part))) return;
      followShown(current);
      stepAside(current);
    });
  });

  // F-205: the ghost of a waiting change shows over the model, which shows
  // the parts the change replaces see-through. A hidden part hides its ghost.
  const ghost = $derived.by((): Ghost => {
    const change = drafted;
    if (!change) return { meshes: [], stands: [] };
    if (view.mode === 'print') return plateGhost(change.meshes, core.meshes, onPlate, plateOf(change.plates, shownPart?.id));
    if (view.mode === 'analyze' && !balancing) return analyzeGhost(subject, change.meshes, core.meshes, beside);
    return ghostOf(balancing ? 'assemble' : view.mode, change.meshes, core.meshes, core.places, change.places, (part, body) => importsOf(core, part).some(({ id }) => id === body));
  });
  $effect(() => {
    const current = scene;
    const now = ghost;
    const mode = view.mode;
    // As in the model: the user looks at the whole that a component comes to.
    const coming = mode === 'assemble' && drafted ? boughtPlaced(drafted) : [];
    if (!current) {
      return;
    }
    void ghostLoader.view(now.meshes).then((loaded) => {
      if (!loaded || scene !== current) {
        return;
      }
      const held = heldBy(current);
      current.setGhost(sceneBodies(now.stands, loaded.bodies));
      inGhost = now.stands;
      ghostMode = mode;
      ghostUnloaded = loaded.failed;
      followShown(current);
      fitCompared(current);
      // The view must not move below a face that is being dragged.
      if (onModel.drag === null) frame(current, (picture) => framing.showGhost(framedAlone(loaded.bodies), picture, held, coming));
      stepAside(current);
    });
  });

  $effect(() => {
    void drawn;
    scene?.setReplaced(besideOthers(view.mode) ? [...replaced, ...standing] : replaced);
  });
  // While a form is open its next click may be for any part, also for one that stands aside.
  $effect(() => {
    void drawn;
    scene?.setAside(standing, keysOf([...aside.parts]), trying === null);
  });

  /** The parts where the joints put them that the user moved in the panel, on the bodies of this view (F-111). */
  const jointed = $derived(view.mode === 'assemble' && drafted === null && view.apart === null ? core.jointsMoved.poses : null);
  $effect(() => {
    void drawn;
    const current = scene;
    const poses = jointed;
    if (!current) return;
    untrack(() => {
      const places = poses && sceneMode === 'assemble' ? shownStands() : [];
      current.setMoved(new Map(places.flatMap(({ key, place }) => (place !== null && poses?.[place] ? [[key, poses[place]] as const] : []))), shocksIn(places));
      cutting.follow(current, false);
      // The parts move through the plane, which cuts them elsewhere then.
      keepPicks();
    });
  });
  /** The meshes of the shocks at `places` that the joints pushed together or pulled apart, by their keys. */
  function shocksIn(places: Stand[]): Map<string, ParsedMesh> {
    const shocks = new Map(core.places.flatMap(({ place, shock }) => (shock ? [[place, shock] as const] : [])));
    return new Map(
      places.flatMap(({ key, handle, place, faces }) => {
        const shock = place === null ? undefined : shocks.get(place);
        const by = shock ? (core.jointsMoved.positions[shock.rod]?.[0] ?? shock.length_mm) - shock.length_mm : 0;
        const mesh = by === 0 ? undefined : loadedBodies.find((body) => body.handle === handle)?.mesh;
        return shock && mesh ? [[key, stretched(mesh, faces, shock, by)] as const] : [];
      }),
    );
  }

  /** Why the view shows a part elsewhere than in its place, if it does. */
  const away = $derived(jointed === null ? null : elsewhere(core, view));
  /** The joint whose axis shows, which is another object only when the core says something new of it. */
  const marksJoint = $derived(markedJoint(core, view));

  // F-117: the skeleton shows while the parts stand on it, sized to them.
  $effect(() => {
    void drawn;
    void ghosted;
    // Parts that are apart stand on it no more.
    scene?.setSkeleton(view.mode === 'assemble' && apart.spreads === null ? skeletonMarks(core, view, marksJoint) : []);
    elements = scene?.elements ?? 0;
  });

  // F-700: the blueprints stand where the user models: in Design mode and
  // beside the parts at their places. A waiting change or an open form shows
  // them as it leaves them.
  const sheets = $derived(besideOthers(view.mode) ? (drafted?.blueprints ?? core.imports.blueprints).filter(({ id }) => !view.hiddenSheets.has(id) || id === menu.laying?.id) : []);
  /** How large each image is, by its file: the project's files, and the one an open form is about. */
  const sheetSizes = $derived(new Map([...core.imports.files.map((file) => [file.file, file.size_px] as const), ...(menu.laying ? [[menu.laying.file, menu.laying.size_px] as const] : [])]));
  /** The pictures, by file: `null` for one that does not show, such as a file the project lacks. */
  let sheetImages = $state.raw<ReadonlyMap<string, SheetImage | null>>(new Map());
  const loadingSheets = new Set<string>();
  const sheetFiles = $derived([...new Set(sheets.map(({ blueprint }) => blueprint.file))].sort().join(' '));
  $effect(() => {
    const current = scene;
    const files = sheetFiles.split(' ').filter(Boolean);
    // A file the user picked again is there now, so it is tried once more.
    void core.imports.files;
    if (!current) return;
    untrack(() => {
      const kept = [...sheetImages].filter(([file, image]) => files.includes(file) && image !== null);
      if (kept.length !== sheetImages.size) sheetImages = new Map(kept);
      for (const file of files) {
        const size = sheetSizes.get(file);
        if (sheetImages.has(file) || loadingSheets.has(file) || !size) continue;
        loadingSheets.add(file);
        void loadSheet(current, file, size).then((image) => {
          loadingSheets.delete(file);
          if (scene === current && sheetFiles.split(' ').includes(file)) sheetImages = new Map([...sheetImages, [file, image]]);
        });
      }
    });
  });

  /** The picture of the image `file`, small enough for the graphics card, or `null` when it cannot be shown. */
  async function loadSheet(current: ViewportScene, file: string, [wide, high]: [number, number]): Promise<SheetImage | null> {
    try {
      const whole = await createImageBitmap(await core.loadImage(file));
      const share = current.shrunk([wide, high]);
      // The core measured the points on an image of this size.
      if (whole.width !== wide || whole.height !== high) return null;
      if (share === 1) return whole;
      const small = await createImageBitmap(whole, { resizeWidth: Math.round(wide * share), resizeHeight: Math.round(high * share), resizeQuality: 'high' });
      whole.close();
      return small;
    } catch {
      return null;
    }
  }
  /** The blueprints whose image cannot be shown. */
  const blankSheets = $derived(sheets.filter(({ blueprint }) => sheetImages.get(blueprint.file) === null).map(({ id }) => id));

  const drawnSheets = $derived.by((): SheetDrawing[] =>
    sheets.flatMap(({ id, blueprint, sheet }) => {
      const size_px = sheetSizes.get(blueprint.file);
      const points = menu.laying?.id === id ? menu.laying.points : null;
      return size_px ? [{ id, file: blueprint.file, sheet, size_px, opacity_pct: blueprint.opacity_pct, points }] : [];
    }),
  );

  // F-101: the lines traced on them, where the user models the parts. A line
  // goes out of sight with its blueprint and with its part.
  const drawnTraces = $derived.by((): TraceDrawing => {
    if (view.mode !== 'design') return NO_TRACES;
    const hidden = hiddenParts();
    const { laying } = menu;
    const lines = (drafted?.traces ?? core.imports.traces).filter(({ part, blueprint }) => !hidden.has(part) && (blueprint === null || !view.hiddenSheets.has(blueprint)));
    const picked = (part: string, id: string) => core.selection?.part === part && core.selection.feature.id === id;
    /** Whether the open form makes the body: the part has none of that name yet. */
    const coming = (part: string, body: string) => part === menu.traced && !core.parts.find(({ id }) => id === part)?.features.some(({ id }) => id === body);
    const sheet = sheets.find(({ id }) => id === laying?.id)?.sheet;
    return {
      lines: lines.map(({ part, feature, curve_mm }) => ({
        along_mm: curve_mm,
        stands_out: laying?.line ? laying.line.part === part && laying.line.feature === feature : picked(part, feature),
      })),
      dots: laying?.dots && sheet ? { sheet, ...laying.dots } : null,
      // A body says how near it is while its form is open, and later once it or a line of it is picked.
      tags: [
        ...farthest(lines, ({ part, feature }, body) => (menu.bar === 'traced' ? coming(part, body) : picked(part, feature) || picked(part, body))),
        ...(menu.placing?.marks ?? []),
      ],
    };
  });
  $effect(() => scene?.setTraces(drawnTraces));
  /** How many blueprints the view draws, for tests. */
  let sheeted = $state(0);
  /** Where the view was before a blueprint's form turned to its image, and the image as it lay last. */
  let beforeSheet: { at: Viewpoint; users: boolean; revision: number | null } | null = null;
  let lastSheet: { from: StandardView; sheet: Sheet } | null = null;
  $effect(() => {
    const current = scene;
    const drawings = drawnSheets;
    const images = new Map([...sheetImages].filter((entry): entry is [string, SheetImage] => entry[1] !== null));
    const laying = menu.laying;
    if (!current) return;
    untrack(() => {
      current.setBlueprints(drawings, images);
      sheeted = current.sheets.length;
      if (laying) keepLooking(current, laying);
      else leaveSheet(current);
    });
  });

  /**
   * Looks straight at the image whose form is open, once it shows and again
   * when it faces another way. Once the user has said how large it is, it
   * stays where it is on the screen, and the model behind it changes its size.
   */
  function keepLooking(current: ViewportScene, { id, from }: NonNullable<typeof menu.laying>): void {
    const now = current.sheets.find((drawing) => drawing.id === id)?.sheet;
    if (!now) return;
    beforeSheet ??= { at: current.viewpoint, users: framing.users, revision: core.project?.revision ?? null };
    const was = lastSheet;
    lastSheet = { from, sheet: now };
    // Another name is the same image.
    if (was && was.from === from && (was.sheet.mm_per_px === now.mm_per_px || current.followSheet(was.sheet, now))) return;
    // Beside the form, since the user clicks its two points.
    current.frameSheet(id, from, coveredByForm());
    framing.move();
  }

  /** Where the forms of the Design tool bar stand. */
  let toolSlot = $state<HTMLElement>();
  /** How much of the picture's left side the open form covers, in CSS pixels. */
  const coveredByForm = (): number => {
    const form = toolSlot?.firstElementChild?.getBoundingClientRect();
    return form && canvas ? form.right - canvas.getBoundingClientRect().left : 0;
  };

  // The part whose cuts are to be moved shows whole beside the form, once: a
  // handle behind the form is out of reach (F-803).
  let slicedSince: number | null = null;
  $effect(() => {
    const [current, box, opened] = [scene, slicedBox, menu.opened];
    if (!current || !box || !toolSlot || slicedSince === opened) return;
    slicedSince = opened;
    current.frameBeside(box, coveredByForm());
  });

  /** The form is gone. When it changed nothing, the view goes back to where it was, as after Reject. */
  function leaveSheet(current: ViewportScene): void {
    const was = beforeSheet;
    beforeSheet = lastSheet = null;
    if (!was || was.revision !== (core.project?.revision ?? null)) return;
    current.goTo(was.at);
    framing.undone(was.users);
  }

  /** The blueprint under the canvas point `x`, `y` that a click opens: one the user did not lock (F-704). */
  function looseSheet(x: number, y: number): string | null {
    if (view.mode !== 'design' || menu.bar !== null) return null;
    const id = scene?.pickSheet(x, y)?.id;
    const laid = core.imports.blueprints.find((b) => b.id === id);
    return laid && !laid.blueprint.locked && actions.isEnabled(`blueprint.edit.${laid.id}`) ? laid.id : null;
  }

  /** Sets the next point of the blueprint whose form is open, where the user clicked on its image. */
  function pointAt(x: number, y: number): void {
    const at = scene?.pickSheet(x, y);
    if (!at || at.id !== menu.laying?.id) return;
    // A click is on a point within its dot, however many pixels of the image that is.
    const beside = scene?.pickSheet(x + 1, y) ?? scene?.pickSheet(x - 1, y);
    menu.laying.onpoint?.(at.px, beside ? (DOT_PX / 2) * Math.hypot(beside.px[0] - at.px[0], beside.px[1] - at.px[1]) : 0);
  }

  /** Tells the form that names the sections of a body which place on the model the user clicked, on a blueprint. */
  function sectionAt(x: number, y: number): void {
    const at = scene?.pickSheet(x, y);
    const sheet = sheets.find(({ id }) => id === at?.id)?.sheet;
    if (at && sheet) menu.placing?.onpoint(placeOf(sheet, at.px).toArray());
  }

  const axles = $derived(core.balance.axles);

  // F-600: where the model balances, which way a part prints, and which of
  // two parts is which. The core says all of it but how far a second part
  // stands aside.
  const analyzeMarks = $derived.by((): Marks => {
    if (!subject || !analyzing) return NO_MARKS;
    if (analyzing === 'centre') {
      const part = subject.kind === 'part' ? core.parts.find((p) => p.id === subject.part) : null;
      const at = subject.kind === 'all' ? core.analysis.centre_of_mass_mm : (part?.weight?.centre_of_mass_mm ?? null);
      return at ? { ...NO_MARKS, centre: { at, bottom: lowest ?? at[2], label: t('analyze.centre') } } : NO_MARKS;
    }
    if (balancing) return balanceMarks(balanceThen(core, menu.draft) ?? core.balance, lowest);
    if (analyzing === 'overhang' && subject.kind === 'part') {
      const pose = plateOf(core.plates, subject.part)?.pose;
      const own = analysedOf(core, subject.part);
      if (!pose || !own?.min_mm || !own.size_mm) return NO_MARKS;
      return { ...NO_MARKS, up: { way: printWay(pose).up, label: t('analyze.up'), min: own.min_mm, size: own.size_mm } };
    }
    const both = sides(core, subject);
    if (analyzing !== 'compare' || !both || !beside) return NO_MARKS;
    const labels =
      subject.kind === 'change'
        ? [t('analyze.before'), t('analyze.after')]
        : subject.kind === 'pair'
          ? [subject.a, subject.b ?? ''].map((part) => partName(part))
          : [];
    return {
      ...NO_MARKS,
      tags: both.map(({ min_mm: [x, y, z], size_mm: [w, d, h] }, i) => {
        const [dx, dy, dz] = i === 0 ? [0, 0, 0] : beside;
        return { at: [x + w / 2 + dx, y + d / 2 + dy, z + h + dz], label: labels[i] ?? '' };
      }),
    };
  });
  /** How low what is in view reaches, in mm. */
  let lowest = $state<number | null>(null);
  $effect(() => {
    void drawn;
    lowest = scene?.extent('z')?.[0] ?? null;
  });
  $effect(() => {
    scene?.setMarks(analyzeMarks);
  });

  // F-600: the overhang map colours each part by the way it lies on its own plate.
  const mapLimit = $derived(analyzing === 'overhang' ? overhangLimit(core) : null);
  $effect(() => {
    void drawn;
    const ways =
      mapLimit === null
        ? null
        : new Map(
            stands
              .filter((stand) => !stand.standard)
              .map(({ key, part }) => {
                const pose = plateOf(core.plates, part)?.pose;
                return [key, pose ? printWay(pose) : null] as const;
              }),
          );
    scene?.setOverhang(mapLimit ?? 0, ways);
  });

  /** What the view marks as picked: the selection, or the faces of a joint's two pieces while one is made. */
  const pickedRefs = $derived(menu.joint ? [menu.joint.a, menu.joint.b].flatMap((piece) => (piece ? [asSelected(piece)] : [])) : core.selectedRefs);

  // The selection shows over its bodies; while measuring, the picks do. A
  // collision in view has the marks for itself: a marked part would cover it.
  $effect(() => {
    void drawn;
    const selection = pickedRefs;
    const unmarked = measuring || clash !== null || unreached !== null || onWay !== null;
    // In Analyze mode the picked part shows alone, so nothing has to say which it is.
    const pointed: Selected[] = buildPlate && view.pointed ? [{ part: view.pointed.part, kind: 'part', reference: null }] : [];
    const chosen = view.mode === 'analyze' ? selection.filter((s) => s.reference) : pointed.length > 0 ? pointed : selection;
    const { faces, edges } = unmarked ? { faces: [], edges: [] } : marks(chosen);
    // The place whose form is open shows which of a part's places it is (F-111).
    const form = view.layoutForm;
    const place = form?.kind === 'place' ? form.place : null;
    if (place !== null && !unmarked) {
      for (const { key, faces: names } of shownStands().filter((s) => s.place === place)) {
        names.forEach((_, face) => faces.push({ body: key, face }));
      }
    }
    scene?.setSelected(faces, edges);
    marked = scene?.marked ?? 0;
  });

  // F-504: a click on a check's finding frames its faces, once they are drawn.
  // The search frames the part it found. Print prep shows the picked part
  // whole on its plate already, so there the request is met at once.
  $effect(() => {
    void drawn;
    const focus = view.focus;
    const current = scene;
    if (!focus || !current) {
      return;
    }
    untrack(() => {
      if (focus.faces === null) {
        if (view.mode === 'print') {
          view.focus = null;
          return;
        }
        const keys = keysOf([focus.part]);
        // A part whose first rebuild or mesh is still on its way is framed once it is there.
        const coming = core.meshes.some((m) => m.part === focus.part && (m.state === 'building' || m.bodies.length > 0));
        if (keys.size === 0 && coming) return;
        view.focus = null;
        if (keys.size === 0) return;
        current.frameBodies(keys);
        framing.move();
        stepAside(current, [focus.part]);
      } else if (current.frameFaces(facesNamed(meant(shownStands()), focus.part, focus.faces), focus.card)) {
        view.focus = null;
        framing.move();
        stepAside(current, [focus.part]);
      }
    });
  });

  // F-109: what the view writes on the model. A size of a waiting change
  // stands on the ghost, a name and a finding on the model as saved.
  const findings = $derived(openFindings(core.checks));

  // F-107: the sizes of what is picked, for a click to change them. Not while
  // a click or a form is about something else, nor beside a change that waits.
  const sized = $derived.by((): SizedPick | null => {
    const busy = measuring || joining || cutting.placing || menu.bar !== null || menu.form !== null;
    if (view.mode !== 'design' || !labelled || busy || core.recovery !== null || lockedBy(core) === 'design.waiting') return null;
    const { selection, selectedRefs } = core;
    if (core.latest === 'feature' && selection) return { part: selection.part, reference: { feature: selection.feature.id } };
    const [only, more] = selectedRefs;
    return only?.reference && !more ? { part: only.part, reference: only.reference } : null;
  });
  $effect(() => {
    const picked = sized;
    // Their faces are those of the mesh in view, which comes after its revision.
    void [core.project?.revision, core.meshes.find((m) => m.part === picked?.part)?.bodies];
    untrack(() => void onModel.follow(picked));
  });
  $effect(() => () => onModel.leave());
  /** What the view writes of them: the one that is typed or dragged alone. */
  const ownSizes = $derived.by((): ViewLabel[] => {
    void drawn;
    const { active, sizes } = onModel;
    return ownLabels(sizes.filter(({ id }) => active === null || id === active), shownStands()).filter(({ places }) => places.length > 0);
  });
  const noEdit = $derived(lockedBy(core));
  // Each is an action, so the palette lists it (NF-20).
  $effect.pre(() => {
    const removes = ownSizes.flatMap(({ own }) =>
      own
        ? [
            actions.register({
              id: own.action,
              label: () => ownTitle(own.size)[0],
              params: () => ownTitle(own.size)[1],
              enabled: () => noEdit === null,
              why: () => noEdit,
              run: () => onModel.edit(own.size.id),
            }),
          ]
        : [],
    );
    return () => removes.forEach((remove) => remove());
  });
  /** The signs of the findings, apart from the other labels: a car has hundreds, and a click changes none of them (NF-05). */
  const signs = $derived.by((): ViewLabel[] => {
    // It changes with the bodies in view, so what else they hang on need not be watched.
    void drawn;
    return signLabels(findings, untrack(shownStands));
  });
  const labels = $derived.by((): ViewLabel[] => {
    void drawn;
    if (!labelled) return [];
    // Beside a size that is typed or dragged the names would only be in the way.
    const names = onModel.active !== null ? [] : nameLabels(
      measuring
        ? picks.flatMap(({ at, picked: { part, ref } }) => {
            const where = 'face' in at ? { faces: [at], edges: [] } : { faces: [], edges: [betweenFaces(at)] };
            return ref ? [{ part, reference: ref, ...where }] : [];
          })
        : // A picked part has no name beside it: its whole body is marked.
          pickedRefs.flatMap((selected) => (selected.reference ? [{ part: selected.part, reference: selected.reference, ...marks([selected]) }] : [])),
    );
    const hidden = hiddenParts();
    // The size that is typed or dragged says its new value itself.
    const typed = ({ part, feature, size }: SizeChange) => onModel.sizes.some((own) => own.id === onModel.active && own.part === part && own.feature === feature && own.name === size);
    const sizes = sizeLabels((drafted?.sizes ?? []).filter((size) => !typed(size)), inGhost.filter((s) => !hidden.has(s.part)));
    // A label needs a face in view: hidden parts have none.
    return [...names, ...ownSizes, ...sizes, ...signs].filter(({ places }) => places.length > 0);
  });
  // Each finding's sign is an action, so the palette lists it (NF-20).
  $effect.pre(() => {
    const removes = findings.map((finding) =>
      actions.register({
        id: findingAction(finding),
        label: () => 'labels.openFinding',
        params: () => ({ part: partName(finding.part), check: checkName(finding.check) }),
        run: () => view.show({ part: finding.part, check: finding.check }),
      }),
    );
    return () => removes.forEach((remove) => remove());
  });

  // The picked faces and edges show over their bodies, and the core measures them.
  $effect(() => {
    scene?.setPicked(picks.map((p) => p.at));
    highlighted = scene?.picked ?? 0;
  });

  $effect(() => {
    const chosen = $state.snapshot(picks).map((p) => p.picked);
    const ticket = (asked += 1);
    // Only the picks start a measurement: the core's state that asking
    // changes, such as its count of commands under way, does not.
    untrack(() => {
      const wait = settling;
      settling = false;
      if (chosen.length === 0) {
        lines = [];
        return;
      }
      // What was measured on other picks goes at once: the next values may take a moment.
      lines = [];
      const show = (now: Line[]) => {
        if (ticket === asked) lines = now;
        return ticket === asked;
      };
      const ask = () => void measure(chosen, (input, tool) => core.read(tool, input), show).then(show);
      if (wait) setTimeout(() => ticket === asked && ask(), SETTLED_MS);
      else ask();
    });
  });

  // What the menu measured was about the selection, the model and the view as they were.
  $effect(() => {
    void view.mode;
    void core.selectedRefs;
    void core.project?.revision;
    menu.clearMeasured();
  });

  $effect(() => {
    scene?.setSection(cutting.section);
    untrack(keepPicks);
  });
  // The next click belongs to what was started last: measuring, a joint or a form of the tool bar.
  $effect(() => {
    if (measuring || joining || menu.bar) cutting.placing = false;
  });

  $effect(() => {
    scene?.setTransparent(transparent);
  });

  $effect(() => {
    scene?.setSmoothLines(smoothLines);
  });

  // The grid follows the theme.
  $effect(() => {
    void theme;
    scene?.setColors(colors());
  });
</script>

<div class="viewport" bind:this={host}>
  <canvas
    bind:this={canvas}
    aria-label={t('viewport.label')}
    data-bodies={drawn.bodies}
    data-triangles={drawn.triangles}
    data-standard-parts={drawn.standardParts}
    data-section={cutting.name}
    data-section-hides={cutting.section?.hidden}
    data-cut={cutting.section ? cutThings.map((thing) => thing.id).join(' ') : undefined}
    data-transparent={transparent}
    data-smooth-lines={smoothLines}
    data-picked={highlighted}
    data-marked={marked}
    data-ghost={ghosted}
    data-aside={standing.size}
    data-skeleton={elements}
    data-blueprints={sheeted}
    data-apart={apartNow}
    data-moved={away ?? undefined}
    data-clash={clashing ? [clashing.things, clashing.faint, clashing.faces, clashing.triangles].join() : undefined}
    data-clash-solid={clashing?.solid}
    data-plate={drawnPlate ? drawnPlate.area.size_mm.join('x') : undefined}
    data-zones={drawnPlate?.area.zones.length}
    data-analyze={analyzing ?? undefined}
    data-shows={view.mode === 'analyze' ? subjectKey(subject) : undefined}
    data-pieces={buildPlate?.pieces.length}
    data-dragging={dragging || undefined}
    class:measuring={measuring || joining || cutting.placing || menu.laying?.onpoint || menu.placing}
    class:dragging
    onpointerdowncapture={takeHold}
    onpointermove={dragTo}
    onpointerdown={(event) => {
      // A click of the primary button picks and one of the right button opens
      // the menu; a drag of either turns or moves the view.
      down = event.button !== 1 && event.isPrimary ? { button: event.button, x: event.offsetX, y: event.offsetY } : null;
    }}
    onpointerup={(event) => {
      const start = down;
      down = null;
      if (dropIt()) return;
      if (!start || event.button !== start.button || Math.hypot(event.offsetX - start.x, event.offsetY - start.y) >= 4) {
        return;
      }
      if (event.button === 2) {
        if (!measuring && !joining && !cutting.placing) void menuAt(event);
      } else if (event.button !== 0) {
        return;
      } else if (cutting.placing) {
        placeAt(event.offsetX, event.offsetY);
      } else if (joining) {
        joinAt(event.offsetX, event.offsetY);
      } else if (measuring) {
        pickAt(event.offsetX, event.offsetY);
      } else if (menu.laying?.onpoint) {
        pointAt(event.offsetX, event.offsetY);
      } else if (menu.placing) {
        sectionAt(event.offsetX, event.offsetY);
      } else {
        selectAt(event.offsetX, event.offsetY, event.shiftKey);
      }
    }}
    onpointercancel={() => {
      down = null;
      drag = null;
      dragging = false;
      scene?.setDragged(NONE, null);
      if (scene) scene.turnable = true;
    }}
    onpointerleave={() => (down = null)}
  ></canvas>
  {#if webgl}
    {#if scene}
      <SectionHandle {scene} {cutting} />
      {#if balancing && view.showsResults && core.waits === null && noEdit === null && axles.state === 'two'}
        {#each core.balance.batteries.filter(({ moves }) => moves) as battery (battery.place)}
          <BatteryHandle
            {scene}
            name={thingAt(core, battery)}
            place={battery.place}
            at={battery.at_mm}
            way={aheadOf(axles)}
            reach={reachOf(axles, battery)}
            mm={view.pushed?.place === battery.place ? view.pushed.mm : 0}
            push={(pushed) => (view.pushed = pushed)}
          />
        {/each}
      {/if}
      {#if menu.slicing}<CutPlanes {scene} slicing={menu.slicing} />{/if}
      <ViewLabels {scene} {labels} {onModel} {clicked} locked={noEdit && t(noEdit)} quiet={measuring || joining || cutting.placing} />
      <div class="tools" role="toolbar" aria-label={t('viewport.tools')} aria-orientation="vertical">
        <ActionButton id="viewport.select"><Icon name="select" /></ActionButton>
        <ActionButton id="viewport.measure"><Icon name="measure" /></ActionButton>
        <ActionButton id="viewport.section"><Icon name="section" /></ActionButton>
        <ActionButton id="viewport.transparency"><Icon name="transparency" /></ActionButton>
        <ActionButton id="viewport.fit"><Icon name="fit" /></ActionButton>
      </div>
      <ViewMenu shown={shownView} smooth={smoothLines} labels={labelled} />
    {/if}
    {#if measuring}
      <section class="measure" class:above={view.mode === 'print'} aria-label={t('viewport.measurePanel')}>
        {#if picks.length === 0}
          <p>{t('viewport.measureHint')}</p>
          {#if cutting.section}<p>{t('viewport.measureCutHint')}</p>{/if}
        {:else}
          <ul class="picked">
            {#each picks as { picked }, i (i)}
              {#if picked.ref}
                {@const name = selectionLabel({ part: picked.part, kind: 'face' in picked.ref ? 'face' : 'edge', reference: picked.ref }, picked.place)}
                <li>{'cut' in picked.ref ? t('viewport.measureCutLine', { name }) : name}</li>
              {/if}
            {/each}
          </ul>
          <Measurements {lines} />
          {#if view.apart !== null}<p>{t('layout.apartMeasure')}</p>{/if}
          {#if away !== null}<p>{t(away === 'moved' ? 'moving.measure' : 'moving.meetMeasure')}</p>{/if}
          <ActionButton id="measure.clear" variant="text" />
        {/if}
      </section>
    {/if}
    {#if !measuring && !joining && core.selectedRefs.length > 0}
      <section class="selection" class:beside={menu.bar !== null} class:below={view.apart !== null || away !== null || mapLimit !== null || clash !== null || unreached !== null || splitCard(core, view, menu) !== null} aria-label={t('selection.panel')}>
        <ul>
          {#each core.selectedRefs as selected, i (i)}
            <li>{selectionLabel(selected)}</li>
          {/each}
        </ul>
        {#if menu.measured.length > 0}<Measurements lines={menu.measured} />{/if}
        <ActionButton id="selection.clear" variant="text" />
      </section>
    {/if}
    <div class="low">
      {#if hiddenCount > 0 || offPlate || waiting > 0 || ghostWaiting > 0 || notShown.length > 0 || ghostNotShown.length > 0 || blankSheets.length > 0}
        <ul class="status" role="status" aria-label={t('viewport.status')}>
          {#if offPlate && shownPart}
            <li class="hidden" data-off-plate={offPlate}>
              <span>{t(`prep.off.${offPlate}`, { part: partName(shownPart.id) })}</span>
              {#if offPlate === 'target' || offPlate === 'unreadable'}
                <ActionButton id="prep.target" variant="text" tone="secondary" />
              {:else if offPlate === 'lost'}
                <ActionButton id="prep.orient" variant="text" tone="secondary" />
              {/if}
            </li>
          {/if}
          {#if hiddenCount > 0}
            <li class="hidden">
              <span>{t('viewport.hidden', { count: hiddenCount })}</span>
              <ActionButton id="parts.showAll" variant="text" tone="secondary" />
            </li>
          {/if}
          {#if waiting > 0}
            <li>{t('viewport.building', { count: waiting })}</li>
          {/if}
          {#if ghostWaiting > 0}
            <li>{t('viewport.buildingPreview', { count: ghostWaiting })}</li>
          {/if}
          {#each notShown as [part, why], i (i)}
            <li class="not-shown">
              <span>{t('viewport.notShown', { part: partName(part), reason: why })}</span>
              {#if broken.has(part)}<ActionButton id={`fix.search.${part}`} variant="text" tone="secondary" />{/if}
            </li>
          {/each}
          {#each ghostNotShown as [part, why], i (i)}
            <li class="not-shown">{t('viewport.notShownPreview', { part: partName(part), reason: why })}</li>
          {/each}
          {#each blankSheets as id (id)}
            <li class="not-shown">{t('blueprint.notShown', { name: readable(id) })}</li>
          {/each}
        </ul>
      {/if}
      {#if view.mode === 'print' && core.project}<PlateBar />{/if}
    </div>
  {:else}
    <div class="no-webgl">
      <p role="alert">{t('viewport.noWebgl')}</p>
      <ActionButton id="problem.open" variant="text" tone="secondary" />
    </div>
  {/if}
  <!-- What stands at the top of the view, one below the other: the mode's
       tool bar, the legend, what the next click does for a joint, the cut
       and the form of the tool in use. -->
  <div class="top">
    {#if core.project && view.mode === 'design'}<DesignBar />{:else if view.mode === 'assemble'}<AssembleBar />{:else if core.project && view.mode === 'print'}<PrintBar />{:else if analyzing}<AnalyzeBar />{/if}
    {#if mapLimit !== null}<OverhangLegend limit={mapLimit} />{/if}
    <!-- Until something of the part is picked: then its name shows here. -->
    {#if asking && asking.fits.length > 0 && core.selectedRefs.every((s) => s.reference === null)}
      <p class="hint">{t('prep.hint', { version: asking.version })}</p>
    {/if}
    <!-- The legend says whose change it is; a fix's card names its own preview itself (F-214), and an optimization is the user's own click. -->
    {#snippet legend()}
      {#if ghosted > 0 && core.compared}
        <p class="legend beside"><span class="dash" aria-hidden="true"></span>{t('versions.legend', { name: versionName(core.compared) })}</p>
      {:else if ghosted > 0 && (core.fixes === null || core.pendingChange === null)}
        <p class="legend"><span class="dash" aria-hidden="true"></span>{t(core.optimize ? 'viewport.legendSize' : core.pendingChange ? 'viewport.legendPreview' : onModel.active === null ? 'viewport.legendDraft' : 'viewport.legendSize')}</p>
      {/if}
    {/snippet}
    {#if !menu.bar}{@render legend()}{/if}
    {#if joining && menu.joint}
      <div class="joining">
        <p role="status">{#if refusedFace}{t(`joint.refused.${refusedFace}`)}{:else if !menu.joint.a}{t('joint.pickFirst')}{:else}{t('joint.pickOther', { part: partName(menu.joint.a.part) })}{/if}</p>
        <ActionButton id="joint.cancel" variant="text" tone="secondary" />
      </div>
    {/if}
    {#if view.apart !== null}
      <div class="apart" role="group" aria-label={t('layout.apart')}>
        <label class="at">
          <span class="name">{t('layout.apart')}</span>
          <input
            type="range"
            min="0"
            max="100"
            step="1"
            value={Math.round(view.apart * 100)}
            aria-label={t('layout.apart')}
            aria-valuetext={t('layout.apartValue', { share: Math.round(view.apart * 100) })}
            oninput={(event) => (view.apart = Number(event.currentTarget.value) / 100)}
          />
          <span class="share">{t('layout.apartValue', { share: Math.round(view.apart * 100) })}</span>
        </label>
        <ActionButton id="layout.together" variant="text" tone="secondary" />
      </div>
    {/if}
    {#if away === 'meet'}
      <div class="apart" role="note">{t('moving.meet')}</div>
    {:else if away === 'moved' && !onWay}
      <div class="apart" role="group" aria-label={t('moving.view')}>
        <span>{t('moving.view')}</span>
        <ActionButton id="layout.jointsBack" variant="text" tone="secondary" />
      </div>
    {/if}
    {#if clash}
      <div class="clash" role="group" bind:this={clashCard} aria-label={t('clash.view')} data-kind={clash.kind === 'overlap' ? 'overlap' : 'close'}>
        <p role="status">
          {clashLine(clash)}
          {#if clash.kind !== 'close' && (sharedHandle === null || (shared?.handle === sharedHandle && shared.mesh === null))}{t('clash.noShape')}{/if}
        </p>
        <ActionButton id="clash.done" variant="text" tone="secondary" />
      </div>
    {:else if unreached}
      <div class="clash" role="group" bind:this={clashCard} aria-label={t('order.view')} data-kind="close">
        <p role="status">{orderLine(unreached)}</p>
        <ActionButton id="clash.done" variant="text" tone="secondary" />
      </div>
    {:else if onWay}
      <div class="clash" role="group" bind:this={clashCard} aria-label={t('way.view')} data-kind={onWay.kind === 'hit' ? 'overlap' : 'close'}>
        <p role="status">{wayLine(onWay, core)}</p>
        <ActionButton id="clash.done" variant="text" tone="secondary" />
      </div>
    {/if}
    {#if scene}<SectionPanel {cutting} things={cutThings} onaxis={(axis) => scene && cutting.across(scene, axis)} />{/if}
    {#if menu.bar}
      <!-- The legend comes and goes while the user types, so it stands beside the form and never moves it. -->
      <div class="tool" bind:this={toolSlot}>
        {#if menu.bar === 'sketch'}
          <ShapeForm />
        {:else if menu.bar === 'import'}
          {#key menu.opened}<ImportPanel />{/key}
        {:else if menu.bar === 'ready'}
          {#key menu.ready}<ReadyPartForm ready={menu.ready} />{/key}
        {:else if menu.bar === 'over'}
          {#if overModel && menu.over}{#key `${menu.over.part}.${menu.over.feature}`}<BodyOverForm part={menu.over.part} model={overModel} />{/key}{/if}
        {:else if menu.bar === 'trace'}
          {#if tracedOn}{#key menu.opened}<TraceForm laid={tracedOn} line={redrawn} />{/key}{/if}
        {:else if menu.bar === 'traced'}
          {#if bodyPart}{#key bodyPart}<TracedBodyForm part={bodyPart} />{/key}{/if}
        {:else if menu.bar === 'mirrored'}
          {#if mirrored}{#key `${mirrored.of.id}.${mirrored.image?.id}`}<MirrorForm of={mirrored.of} image={mirrored.image} />{/key}{/if}
        {:else if menu.bar === 'swap'}
          {#if swapping}{#key `${swapping.part}.${swapping.feature.id}`}<SwapForm part={swapping.part} feature={swapping.feature} />{/key}{/if}
        {:else if menu.bar === 'cuts'}
          {#if sliced}{#key sliced.id}<CutsForm part={sliced} box={slicedBox} />{/key}{/if}
        {:else}
          {#key menu.bar}<DesignForm button={menu.bar} />{/key}
        {/if}
        {@render legend()}
      </div>
    {/if}
  </div>
  {#if (view.mode === 'assemble' || view.mode === 'analyze') && drawn.bodies > 0}
    <div class="foot">
      <ul class="key" aria-label={t('viewport.key')}>
        {#if drawn.bodies > drawn.standardParts && mapLimit === null}<li><span class="swatch" aria-hidden="true"></span>{t('viewport.keyPart')}</li>{/if}
        {#if drawn.standardParts > 0}<li><span class="swatch bought" aria-hidden="true"></span>{t(view.mode !== 'analyze' || balancing ? 'viewport.keyBought' : mapLimit === null ? 'analyze.keyBought' : 'analyze.keyBoughtMap')}</li>{/if}
        {#if elements > 0}<li><span class="swatch line" aria-hidden="true"></span>{t('viewport.keySkeleton')}</li>{/if}
      </ul>
    </div>
  {/if}
  {#if core.project}
    <TargetLine part={shownPart?.id ?? null} made={(shownPart ?? core.project).made_for} bought={shownPart?.not_printed} place="viewport" />
  {/if}
</div>

<style>
  .viewport {
    flex: 1;
    position: relative;
    min-height: 0;
    background: var(--viewport);
    overflow: hidden;
  }
  canvas {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    display: block;
    outline: none;
  }
  /* Everything that floats over the model is lifted off it (elev-2). */
  .tools {
    position: absolute;
    left: 12px;
    top: 50%;
    transform: translateY(-50%);
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 3px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    box-shadow: var(--elev-2);
  }
  .tools :global(.ib[aria-pressed='true']) {
    background: var(--sunken);
  }
  /* Clicks beside what stands here go to the view. It ends above the "made for" line. */
  .top {
    position: absolute;
    inset: 12px 12px 40px;
    container-type: inline-size;
    display: flex;
    flex-direction: column;
    gap: 8px;
    pointer-events: none;
  }
  .apart {
    flex: none;
    align-self: center;
    pointer-events: auto;
    box-sizing: border-box;
    max-width: 100%;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 12px;
    padding: 5px 6px 5px 12px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    font-size: 12px;
    box-shadow: var(--elev-2);
  }
  /* The slider and its button stay on one line; the pressed button above says what they belong to. */
  @container (max-width: 480px) {
    .apart .name {
      display: none;
    }
  }
  .at {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .at input {
    width: 160px;
    accent-color: var(--accent);
  }
  .share {
    font-variant-numeric: tabular-nums;
    min-width: 40px;
    text-align: right;
  }
  canvas.measuring {
    cursor: crosshair;
  }
  canvas.dragging {
    cursor: grabbing;
  }
  /* Below the view menu. */
  .selection {
    position: absolute;
    top: 52px;
    right: 12px;
    max-width: min(360px, calc(100% - 24px));
    padding: 8px 10px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    font-size: 12px;
    box-shadow: var(--elev-2);
  }
  /* Room for the tool bar's form at the left. */
  .selection.beside {
    max-width: min(360px, calc(100% - 384px));
  }
  /* The exploded view's slider and a collision's line take the room at the top. */
  .selection.below {
    top: auto;
    bottom: 40px;
  }
  .selection ul {
    margin: 0 0 6px;
    padding: 0;
    list-style: none;
    overflow-wrap: anywhere;
  }
  .measure {
    position: absolute;
    right: 12px;
    bottom: 40px;
    max-width: min(280px, calc(100% - 24px));
    padding: 8px 10px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    font-size: 12px;
    box-shadow: var(--elev-2);
  }
  .measure p {
    margin: 0;
    color: var(--muted);
  }
  .measure ul {
    margin: 0 0 6px;
    padding: 0;
    list-style: none;
  }
  .picked {
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  /* In Print prep the foot of the view is the plate's bar. */
  .measure.above {
    top: 52px;
    bottom: auto;
  }
  /* What stands above the "made for" line: the view's status, and the bar of a build plate. */
  .low {
    position: absolute;
    left: 12px;
    right: 12px;
    bottom: 40px;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
    pointer-events: none;
  }
  .status {
    pointer-events: auto;
    max-width: min(480px, 100%);
    margin: 0;
    padding: 6px 10px;
    list-style: none;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    font-size: 12px;
    color: var(--muted);
    box-shadow: var(--elev-2);
  }
  .hidden,
  .not-shown {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .not-shown {
    color: var(--bad);
    overflow-wrap: anywhere;
  }
  .hidden span,
  .not-shown span {
    flex: 1;
    min-width: 0;
  }
  .hidden :global(.btn),
  .not-shown :global(.btn) {
    flex: none;
    color: var(--text);
  }
  .tool {
    flex: 0 1 auto;
    min-height: 0;
    display: flex;
    gap: 8px;
  }
  .tool .legend {
    flex: 0 1 auto;
    align-self: flex-start;
  }
  .legend {
    flex: none;
    align-self: center;
    margin: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px;
    background: var(--panel);
    border: 1px solid var(--accent);
    border-radius: 8px;
    font-size: 12px;
    color: var(--accent);
    pointer-events: none;
    box-shadow: var(--elev-2);
  }
  /* Out from under the card that compares the version. */
  .legend.beside {
    align-self: flex-start;
    max-width: 45%;
    overflow-wrap: anywhere;
  }
  .hint {
    flex: none;
    align-self: center;
    margin: 0;
    padding: 5px 10px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    font-size: 12px;
    box-shadow: var(--elev-2);
  }
  /* In a small view the names of what is picked take the room. */
  @container (max-width: 760px) {
    .hint {
      display: none;
    }
  }
  /* What the next click does, where the eye is: over the model, below the tool bar. */
  .joining {
    flex: none;
    align-self: center;
    pointer-events: auto;
    box-sizing: border-box;
    max-width: min(460px, 100%);
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 8px 8px 12px;
    background: var(--panel);
    border: 1px solid var(--accent);
    border-radius: 8px;
    box-shadow: var(--elev-2);
  }
  .joining p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .joining :global(.btn) {
    flex: none;
  }
  /* What the view marks, in the colour it marks it with. */
  .clash {
    flex: none;
    align-self: center;
    pointer-events: auto;
    box-sizing: border-box;
    max-width: min(560px, 100%);
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 6px 8px 6px 12px;
    background: var(--panel);
    border: 1px solid var(--bad);
    border-radius: 8px;
    font-size: 12px;
    box-shadow: var(--elev-2);
  }
  .clash[data-kind='close'] {
    border-color: var(--warn);
  }
  .clash p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .clash :global(.btn) {
    flex: none;
  }
  /* What the colours mean, at the foot of the assembly as the mockup draws it. */
  .foot {
    position: absolute;
    inset: auto 0 8px;
    container-type: inline-size;
    pointer-events: none;
  }
  .key {
    display: flex;
    justify-content: flex-end;
    gap: 14px;
    margin: 0;
    padding: 2px 14px;
    list-style: none;
    font-size: 12px;
    color: var(--muted);
  }
  .key li {
    display: flex;
    align-items: center;
    gap: 6px;
    white-space: nowrap;
  }
  /* The "made for" line needs the room. */
  @container (max-width: 700px) {
    .key {
      display: none;
    }
  }
  .swatch {
    box-sizing: border-box;
    width: 12px;
    height: 10px;
    border: 1px solid var(--model-edge);
    background: var(--model);
  }
  .swatch.bought {
    background: var(--standard-part);
  }
  .swatch.line {
    width: 16px;
    height: 0;
    border: 0;
    border-top: 1.5px dashed var(--muted);
    background: none;
  }
  .dash {
    width: 16px;
    border-top: 2px dashed var(--accent);
  }
  .no-webgl {
    position: absolute;
    inset: 0;
    margin: auto;
    height: fit-content;
    max-width: 360px;
    text-align: center;
    color: var(--muted);
  }
  .no-webgl p {
    margin: 0 0 10px;
  }
</style>
