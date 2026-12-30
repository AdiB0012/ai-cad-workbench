// The right-click menu's state (F-120): which menu is open and where, the
// form, the question or the joint picker it opened, and what "Measure" measured. It belongs to
// the window (AD-01): a change goes to the core as one `edit_call`, and comes
// back as a patch. The Design tool bar's open form is here too (F-902).
import type { Axis3, EditResult, JointKind, PreviewView, Vec3 } from '../core/types';
import type { CoreState } from '../core-state.svelte';
import type { MessageKey } from '../i18n/index.svelte';
import type { Apart } from '../joints/choice';
import type { JointPick, JointStart, Piece } from '../joints/pieces';
import type { ReadyPart } from '../ready';
import type { Placed } from '../swap';
import type { View } from '../view.svelte';
import { measure, type Line, type Picked } from '../viewport/measure';
import type { JointWish } from './cuts';
import type { DesignTool } from './design-bar';
import type { Reference, Target, ToolForm } from './forms';
import type { ShownFrom } from './imports';

/** The forms that open beside the view. */
export type BarForm = DesignTool | 'ready' | 'over' | 'mirrored' | 'trace' | 'traced' | 'cuts' | 'swap';

/** An open menu: about the selection or the picked feature, at a point of the window. */
export interface OpenMenu {
  about: 'selection' | 'feature';
  x: number;
  y: number;
}

/** A step that waits for the user's OK (`risk: confirm`, F-209), in the window's language: a call of a tool, or a command that is no edit of the model. */
export type Question = Asked & (AskedCall | { /** Resolves to whether it worked. */ command: () => Promise<boolean> });

interface AskedCall {
  tool: string;
  input: unknown;
  /** What the history calls it. */
  label: string;
}

interface Asked {
  title: string;
  /** What the call does, before the user says yes. */
  text: string;
  /** What the button that runs it says. */
  yes: MessageKey;
}

/** The blueprint an open form is about: what the viewport marks on it, and what a click on it says (F-700). */
export interface Laying {
  id: string;
  /** Its image, and how wide and high that is: the project may not know it yet. */
  file: string;
  size_px: [number, number];
  /** Where the image shows the model from: the view turns there when the form opens, and when that changes. */
  from: ShownFrom;
  /** The two points its size goes by, in pixels of the image, or `null` for one that is not there yet, and for both where the form asks for neither. */
  points: [[number, number] | null, [number, number] | null] | null;
  /** The line being traced on it, by its part and its sketch, its points, and which of them the core calls wrong (F-101). */
  line?: { part: string; feature: string };
  dots?: { at: [number, number][]; wrong: number[] };
  /** Takes the point the user clicks next, or `null` while a click means what it always does. `reach` is how near to another point a click is on it, in pixels of the image. */
  onpoint: ((px: [number, number], reach: number) => void) | null;
}

/** The sections an open form names along a body, for the viewport (F-101). */
export interface Placing {
  /** Where each one stands, on the line above it, with its name. */
  marks: { at_mm: [number, number, number]; text: string }[];
  /** Takes the place on the model that the user clicks on a drawing. */
  onpoint: (at_mm: [number, number, number]) => void;
}

/** The cuts an open form moves, as the viewport draws them over the part (F-803). */
export interface Slicing {
  part: string;
  /** Each cut that lies in the part, by its number in the form. */
  cuts: { id: string; number: number; across: Axis3; at: number; corners: Vec3[] }[];
  /** The cut whose fields or handle the user has. */
  picked: string | null;
  /** From where to where the part reaches along `axis`, in mm. */
  reach: (axis: Axis3) => [number, number];
  onpick: (id: string) => void;
  onmove: (id: string, at: number) => void;
}

/** The joint at a cut that is being picked (F-507), for the picker. */
export interface CutJoint {
  /** The number of the cut in its form. */
  number: number;
  /** What the user asked for there, or `null` while the app picks. */
  wish: JointWish | null;
  /** The kind that stands there now, or `null` without one. */
  stands: JointKind | null;
  ask: (comesApart: Apart) => Promise<EditResult | null>;
  take: (wish: JointWish | null) => void;
}

/** Where the menu of a row opens: at the pointer, or below the row for the keyboard's menu key. */
export function menuPoint(event: MouseEvent): [number, number] {
  if (event.button === 2) return [event.clientX, event.clientY];
  const row = (event.currentTarget as HTMLElement).getBoundingClientRect();
  return [row.left + 12, row.bottom];
}

/** Opens the menu of a part's row. It is about the selection the part belongs to; a part that is not selected is selected first. */
export async function showPartMenu(core: CoreState, menu: EditMenu, event: MouseEvent, part: string): Promise<void> {
  event.preventDefault();
  const at = menuPoint(event);
  const selected = core.selectedRefs.some((s) => s.kind === 'part' && s.part === part);
  await menu.showOnce(selected ? Promise.resolve(true) : core.selectTarget({ part: { part } }, false), 'selection', ...at);
}

export class EditMenu {
  open = $state.raw<OpenMenu | null>(null);
  form = $state.raw<ToolForm | null>(null);
  question = $state.raw<Question | null>(null);
  /**
   * The joint being made (F-507). While one of its pieces is missing, the
   * viewport waits for a click on it; with both, the picker shows.
   */
  joint = $state.raw<JointPick | null>(null);
  /** Finds the two faces where a face or a part touches another piece; the viewport sets it, as it has the meshes. */
  touching: ((start: JointStart) => JointPick | null) | null = null;
  /** Whether the viewport shows a part turned otherwise than as modeled; the viewport sets it. */
  turned: ((part: string) => boolean) | null = null;
  /** Whether a piece's face is flat; the viewport sets it too. */
  flat: ((piece: Piece) => boolean) | null = null;
  /** The form that is open beside the view: that of a button of the Design tool bar, that of a ready-made part (ACW-150), the one that builds a body over an imported model (F-704), the one of a mirrored part (F-101), one of the two that shape a body from blueprints, the one that moves the cuts of a part (F-803), or the one that swaps a component (F-405). */
  bar = $state<BarForm | null>(null);
  /** The ready-made part its form is for. */
  ready = $state<ReadyPart>('motor_mount');
  /** The imported model its form builds a body over. */
  over = $state.raw<{ part: string; feature: string } | null>(null);
  /** The part its form mirrors, and the mirror image it changes, or `null` for a new one. */
  mirror = $state.raw<{ of: string; image: string | null } | null>(null);
  /** The component its form puts another one in the place of: the part that holds it, and its feature there. */
  swap = $state.raw<Placed | null>(null);
  /** The blueprint its form traces a line on, and the line it draws anew, by its part and its sketch, or `null` for a new one (F-101). */
  trace = $state.raw<{ blueprint: string; line: { part: string; feature: string } | null } | null>(null);
  /** The part whose traced lines its form lays a body along. */
  traced = $state<string | null>(null);
  /** The part whose cuts its form moves. */
  cut = $state<string | null>(null);
  /** Those cuts, for the viewport. */
  slicing = $state.raw<Slicing | null>(null);
  /** The joint at one of them that the picker is open for. */
  cutJoint = $state.raw<CutJoint | null>(null);
  /** The component the library sends to the bar's Component form, which takes it and clears it (F-404). */
  component = $state<string | null>(null);
  /** The blueprint whose form the bar's Import opens, which takes it and clears it; without one it asks for a file (F-700). */
  blueprint = $state<string | null>(null);
  /** The image whose blueprint form is open, for the viewport. */
  laying = $state.raw<Laying | null>(null);
  /** The sections of the form that lays a body along lines, once it has one. */
  placing = $state.raw<Placing | null>(null);
  /** How many times a form of the bar was asked for: an open one that is asked for again starts at what is selected. */
  opened = $state(0);
  /**
   * What the shape form would make, as the core answered it: the viewport
   * draws its ghost like that of a change that waits (F-205). Nothing waits
   * in the core, so it goes with the form.
   */
  draft = $state.raw<PreviewView | null>(null);
  /** Whether the project tree asks for the name of a new part. */
  naming = $state(false);
  /**
   * Whether the core works on what a form sent. No other form opens until
   * it has answered, so the answer always finds the form it is for.
   */
  sending = $state(false);
  /**
   * Takes a feature the user picked in the project tree, while the tool
   * bar's form is open: a sketch or a feature to copy fills its field. An
   * arrow key that only passes over a feature picks nothing for it.
   */
  onfeature: ((part: string, feature: string) => void) | null = null;
  /** What "Measure" measured on the selection, until the selection or the model changes. */
  measured = $state.raw<Line[]>([]);
  /** Counts what was asked, so only the newest answer shows. */
  private asked = 0;
  /** Counts what a menu that waits for the core must not outlive. */
  private waiting = 0;

  /** The one picked face of `target` that something can stand on, or `null`. */
  flatFace({ part, references }: Target): Reference | null {
    const only = references.length === 1 ? references[0]! : null;
    if (!only || !('face' in only)) return null;
    return (this.flat?.({ part, face: only.face }) ?? true) ? only : null;
  }

  /** Opens the menu at a point of the window. */
  show(about: OpenMenu['about'], x: number, y: number): void {
    this.open = { about, x, y };
  }

  /**
   * Opens the menu once `ready` says that the core selected what was
   * clicked. The core may answer late, after a rebuild: a press, a key or
   * another menu in between drops this one, so it never comes up under a
   * later action.
   */
  async showOnce(ready: Promise<boolean>, about: OpenMenu['about'], x: number, y: number): Promise<void> {
    const ticket = (this.waiting += 1);
    if ((await ready) && ticket === this.waiting) {
      this.show(about, x, y);
    }
  }

  /** Closes the menu, and drops one that waits for the core. */
  hide(): void {
    this.waiting += 1;
    this.open = null;
  }

  /**
   * Starts a joint, and opens the picker once both pieces are known. A piece
   * that `start` does not name is the one that touches it; when nothing
   * does, the user clicks its face next.
   */
  join(view: View, start: JointStart): void {
    // One form at a time.
    this.bar = null;
    const named = 'part' in start ? { a: null, b: null } : start;
    this.joint = named.b ? named : (this.touching?.(start) ?? named);
    if (this.joint.b) view.dialog = 'joint';
    // The next click is on another part, and Print prep shows one alone.
    else if (view.mode === 'print') view.mode = 'design';
  }

  /**
   * Measures the selected faces or edges with the core's `measure@1`
   * (F-109): as modeled, since a selection is of a part and not of a place.
   */
  async measure(core: CoreState, target: Target): Promise<void> {
    const ticket = (this.asked += 1);
    const picks: Picked[] = target.references.map((ref) => ({ part: target.part, turned: this.turned?.(target.part), ref }));
    const show = (lines: Line[]) => {
      if (ticket === this.asked) this.measured = lines;
      return ticket === this.asked;
    };
    show(await measure(picks, (input) => core.read('measure', input), show));
  }

  /** Drops what was measured: it was about another selection or model. */
  clearMeasured(): void {
    this.asked += 1;
    this.measured = [];
  }
}
