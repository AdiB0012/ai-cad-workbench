// What a form of the Design tool bar would make, while the user fills it in
// (F-107, F-205; docs/architecture.md, "Design tool bar"): the core answers
// the calls of the form as they are now, the view shows that as a ghost, and
// nothing is committed until the form sends them as one undo step (AC-23).
import { onMount, untrack } from 'svelte';
import type { EditCall, EditResult, PreviewView } from '../core/types';
import type { CoreState } from '../core-state.svelte';
import { Coalescer } from '../edit/coalesce';
import { learnNames } from '../names.svelte';
import { lockedBy } from './design-bar';
import type { EditMenu } from './edit-menu.svelte';

export class Draft {
  /** The calls as they are now, by which an answer finds out whether it is still about them, or `null` while something is missing. */
  readonly key = $derived.by(() => {
    const calls = this.calls();
    return calls && JSON.stringify(calls);
  });
  /** The core's newest answer, and the calls it is about, or `null` for its result when they did not reach a tool. */
  private answer = $state.raw<{ key: string; of: number | undefined; result: EditResult | null } | null>(null);
  /** The answer to what the form holds now, or `null` until it is there. One the user asked for is about the model as it was then. */
  readonly shown = $derived.by(() => {
    const { answer, key, onAsk, core } = this;
    return answer?.key === key && (!onAsk || answer?.of === core.project?.revision) ? answer : null;
  });
  /** Whether the core works on the answer the user asked for. */
  looking = $state(false);
  /** Whether the user asks for each answer, as it takes long, in place of one for every change. */
  readonly onAsk: boolean;
  private readonly core: CoreState;
  private readonly menu: EditMenu;
  private readonly calls: () => EditCall[] | null;
  /** The form is gone, such as after a change of mode: a late answer shows nowhere. */
  private gone = false;
  private readonly live: Coalescer<string>;

  /** Made while the form is: it lives as long. `shows` says what of an answer the view draws, and with `onAsk` only {@link look} asks for one. */
  constructor(core: CoreState, menu: EditMenu, calls: () => EditCall[] | null, shows: (preview: PreviewView | null) => PreviewView | null = (preview) => preview, onAsk = false) {
    this.core = core;
    this.menu = menu;
    this.calls = calls;
    this.onAsk = onAsk;
    this.live = new Coalescer<string>(async (asked) => {
      const of = core.project?.revision;
      const draft = await core.previewAll(JSON.parse(asked) as EditCall[]);
      this.looking = false;
      if (this.gone || menu.sending || asked !== this.key) return;
      menu.draft = shows(draft?.preview ?? null);
      // What it would make has a name already, for what the form says about it.
      learnNames(core.parts, draft?.preview ?? null);
      this.answer = draft && { key: asked, of, result: draft.result };
    });
    $effect(() => {
      // The ghost follows the fields, and the model below them. While the
      // form's own calls are made, it stays until the part shows them.
      void core.project?.revision;
      const [asked, sending] = [lockedBy(core) === null ? this.key : null, menu.sending];
      untrack(() => {
        if (sending) return;
        if (onAsk) {
          // The ghost goes with the answer it belongs to.
          if (this.shown === null) menu.draft = null;
        } else if (asked) {
          this.live.push(asked);
        } else {
          this.live.drop();
          menu.draft = null;
        }
      });
    });
    onMount(() => () => {
      this.gone = true;
      this.live.drop();
      menu.draft = null;
      learnNames(core.parts, core.pendingChange);
    });
  }

  /** Whether the form can send its calls now. */
  get ready(): boolean {
    return this.key !== null && !this.menu.sending && lockedBy(this.core) === null;
  }

  /** Asks for the answer to what the form holds now. */
  look(): void {
    if (!this.ready || this.looking || !this.key) return;
    this.looking = true;
    this.live.push(this.key);
  }

  /** Sends the calls, one undo step called `label`. Says whether the core made them all, and the form is still there to hear it. */
  async send(label: string): Promise<boolean> {
    const [calls, key, of] = [this.calls(), this.key, this.core.project?.revision];
    if (!this.ready || !calls || !key) return false;
    this.menu.sending = true;
    this.live.drop();
    const [first, ...more] = calls;
    const result = more.length === 0 ? await this.core.edit(first!.tool, first!.input, label) : await this.core.editAll(calls, label);
    this.menu.sending = false;
    if (this.gone) return false;
    if (result?.ok) return true;
    this.answer = { key, of, result };
    return false;
  }
}
