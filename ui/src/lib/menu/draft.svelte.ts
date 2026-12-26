// What a form of the Design tool bar would make, while the user fills it in
// (F-107, F-205; docs/architecture.md, "Design tool bar"): the core answers
// the calls of the form as they are now, the view shows that as a ghost, and
// nothing is committed until the form sends them as one undo step (AC-23).
import { onMount, untrack } from 'svelte';
import type { EditCall, EditResult, PreviewView } from '../core/types';
import type { CoreState } from '../core-state.svelte';
import { Coalescer } from '../edit/coalesce';
import { lockedBy } from './design-bar';
import type { EditMenu } from './edit-menu.svelte';

export class Draft {
  /** The calls as they are now, by which an answer finds out whether it is still about them, or `null` while something is missing. */
  readonly key = $derived.by(() => {
    const calls = this.calls();
    return calls && JSON.stringify(calls);
  });
  /** The core's newest answer, and the calls it is about, or `null` for its result when they did not reach a tool. */
  private answer = $state.raw<{ key: string; result: EditResult | null } | null>(null);
  /** The answer to what the form holds now, or `null` until it is there. */
  readonly shown = $derived(this.answer !== null && this.answer.key === this.key ? this.answer : null);
  private readonly core: CoreState;
  private readonly menu: EditMenu;
  private readonly calls: () => EditCall[] | null;
  /** The form is gone, such as after a change of mode: a late answer shows nowhere. */
  private gone = false;
  private readonly live: Coalescer<string>;

  /** Made while the form is: it lives as long. `shows` says what of an answer the view draws. */
  constructor(core: CoreState, menu: EditMenu, calls: () => EditCall[] | null, shows: (preview: PreviewView | null) => PreviewView | null = (preview) => preview) {
    this.core = core;
    this.menu = menu;
    this.calls = calls;
    this.live = new Coalescer<string>(async (asked) => {
      const draft = await core.previewAll(JSON.parse(asked) as EditCall[]);
      if (this.gone || menu.sending || asked !== this.key) return;
      menu.draft = shows(draft?.preview ?? null);
      this.answer = draft && { key: asked, result: draft.result };
    });
    $effect(() => {
      // The ghost follows the fields, and the model below them. While the
      // form's own calls are made, it stays until the part shows them.
      void core.project?.revision;
      const [asked, sending] = [lockedBy(core) === null ? this.key : null, menu.sending];
      untrack(() => {
        if (sending) return;
        if (asked) {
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
    });
  }

  /** Whether the form can send its calls now. */
  get ready(): boolean {
    return this.key !== null && !this.menu.sending && lockedBy(this.core) === null;
  }

  /** Sends the calls, one undo step called `label`. Says whether the core made them all, and the form is still there to hear it. */
  async send(label: string): Promise<boolean> {
    const [calls, key] = [this.calls(), this.key];
    if (!this.ready || !calls || !key) return false;
    this.menu.sending = true;
    this.live.drop();
    const [first, ...more] = calls;
    const result = more.length === 0 ? await this.core.edit(first!.tool, first!.input, label) : await this.core.editAll(calls, label);
    this.menu.sending = false;
    if (this.gone) return false;
    if (result?.ok) return true;
    this.answer = { key, result };
    return false;
  }
}
