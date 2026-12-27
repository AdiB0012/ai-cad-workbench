// The sizes of what is picked, on the model (F-107, F-109;
// docs/architecture.md, "Sizes on the model"): which show, whose field is
// open, and the drag under way. It belongs to the window (AD-01): the sizes
// and the ghost come from the core, and a new value goes there as one hand
// edit.
import type { EditResult, ModelSize, Selected, Vec3 } from '../core/types';
import type { CoreState } from '../core-state.svelte';
import { kernelBroke } from '../failure';
import type { EditMenu } from '../menu/edit-menu.svelte';
import { refusalText } from '../refusal';
import type { FaceAt } from '../viewport/scene';
import { Coalescer } from './coalesce';
import { draggedTo, ownSize, sizeCall, type LabelledCall, type OwnSize } from './own-size';

/** What the sizes are of: the one thing that is picked. */
export interface Picked {
  part: string;
  reference: NonNullable<Selected['reference']>;
}

/** A face that is dragged. */
export interface Drag {
  size: OwnSize;
  face: FaceAt;
  /** The point of the face the arrow stands at, and the face's normal there. */
  point: Vec3;
  way: Vec3;
}

export class OnModel {
  private readonly core: CoreState;
  private readonly menu: EditMenu;
  private picked = $state.raw<Picked | null>(null);
  private answered = $state.raw<ModelSize[]>([]);
  /** The sizes beside what is picked, with what their fields hold now. */
  readonly sizes = $derived.by((): OwnSize[] => {
    const { picked, core } = this;
    const features = picked && core.parts.find((p) => p.id === picked.part)?.features;
    return features ? this.answered.flatMap((size) => ownSize(picked.part, size, features, core.parameters) ?? []) : [];
  });
  /** The size whose field, or whose "Why?", is open in its place. After a drag the core refused, with that value and why. */
  open = $state.raw<{ id: string; tried?: { text: string; result: EditResult } } | null>(null);
  drag = $state.raw<Drag | null>(null);
  /** The size as it is dragged, in mm. */
  value = $state(0);
  /** Whether the core refused the newest value of the drag it answered. */
  refused = $state(false);
  /** Whether a new value is on its way to be kept. */
  sending = $state(false);
  /** The revision the open field or the drag began at. */
  private began = 0;
  /** Counts what the core was asked for, so only the newest answer shows. */
  private asked = 0;
  private readonly live = new Coalescer<number>((value) => this.preview(value));

  constructor(core: CoreState, menu: EditMenu) {
    this.core = core;
    this.menu = menu;
  }

  /** The size that is typed or dragged now: it stands alone meanwhile. */
  get active(): string | null {
    return this.drag?.size.id ?? this.open?.id ?? null;
  }

  /**
   * Shows the sizes of `picked` as the core has them now; `null` shows none.
   * Something else picked, or a change of the model from elsewhere, ends
   * what is typed or dragged. Another pick does so also while the value is
   * on its way: its own sizes show at once.
   */
  async follow(picked: Picked | null): Promise<void> {
    const same = JSON.stringify(picked) === JSON.stringify(this.picked);
    if (this.revision !== this.began) this.leave();
    if (!same) {
      this.drop();
      this.picked = picked;
      this.answered = [];
    }
    const turn = (this.asked += 1);
    if (picked === null) return;
    const sizes = await this.core.sizesOf(picked.part, picked.reference);
    if (turn === this.asked) this.answered = sizes;
  }

  /** Opens the field of the size `id` in its place, or what says why the app worked it out so. */
  edit(id: string): void {
    this.leave();
    if (this.sending) return;
    this.began = this.revision;
    this.open = { id };
  }

  /** Starts a drag of the face of a size. */
  grab(drag: Drag): void {
    this.leave();
    if (this.sending) return;
    this.began = this.revision;
    this.value = drag.size.value;
    this.refused = false;
    this.drag = drag;
  }

  /** The face is dragged by `by` mm along its normal from where it was. The ghost follows as fast as the core rebuilds. */
  pull(by: number): void {
    if (!this.drag || this.sending) return;
    const to = draggedTo(this.drag.size, by);
    if (to === this.value) return;
    this.value = to;
    if (to !== this.drag.size.value) {
      this.live.push(to);
      return;
    }
    this.live.drop();
    this.refused = false;
    this.menu.draft = null;
  }

  /** How far the dragged face stands from where it was, in mm along its normal. */
  get pulled(): number {
    return this.drag ? (this.value - this.drag.size.value) * (this.drag.size.moves ?? 0) : 0;
  }

  /** Ends the drag and keeps its value: one undo step, however many values it went through. One the core refuses waits in the field. */
  async release(): Promise<void> {
    const { drag, value } = this;
    if (!drag || this.sending) return;
    const call = value === drag.size.value ? null : this.callFor(drag.size, value);
    if (!call) {
      this.leave();
      return;
    }
    this.live.drop();
    const result = await this.send(drag.size, call, value);
    if (this.drag !== drag) return;
    this.drag = null;
    this.menu.draft = null;
    if (result && !result.ok) {
      this.began = this.revision;
      this.open = { id: drag.size.id, tried: { text: String(value), result } };
    }
  }

  /**
   * Sends `call`, which gives `size` the number `value`, as one undo step.
   * Its size shows the number until the core has said it again. A refusal is
   * for the field to show; when the user went on to something else meanwhile,
   * the app's notice says it.
   */
  async send(size: OwnSize, call: LabelledCall, value: number | null): Promise<EditResult | null> {
    const at = this.drag ?? this.open;
    this.sending = true;
    const result = await this.core.edit(call.tool, call.input, call.label);
    this.sending = false;
    if (result?.ok && value !== null) {
      this.answered = this.answered.map((one) => (one.feature === size.feature && one.name === size.name ? { ...one, value } : one));
    }
    if (result?.error && at !== (this.drag ?? this.open)) {
      this.core.failure = { code: kernelBroke(result.error) ? 'refused' : 'edit_refused', detail: refusalText(result.error) };
    }
    return result;
  }

  /** Lets go of what is typed or dragged, and changes nothing. A value on its way to be kept is not called back. */
  leave(): void {
    if (!this.sending) this.drop();
  }

  private drop(): void {
    if (this.active === null) return;
    this.live.drop();
    this.open = null;
    this.drag = null;
    this.menu.draft = null;
  }

  private get revision(): number {
    return this.core.project?.revision ?? 0;
  }

  private callFor(size: OwnSize, value: number) {
    const features = this.core.parts.find((p) => p.id === size.part)?.features ?? [];
    return sizeCall(size, String(value), false, features, this.core.parameters);
  }

  private async preview(value: number): Promise<void> {
    const { drag } = this;
    const call = drag && this.callFor(drag.size, value);
    if (!call) return;
    const { tool, input } = call;
    const draft = await this.core.previewAll([{ tool, input }]);
    // The drag ended meanwhile, or is back where it began.
    if (drag !== this.drag || this.sending || this.value === drag.size.value) return;
    this.refused = draft !== null && !draft.result.ok;
    this.menu.draft = draft?.preview ?? null;
  }
}
