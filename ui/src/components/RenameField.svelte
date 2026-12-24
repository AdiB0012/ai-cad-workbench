<script lang="ts">
  // The field for another name of a part or a feature, in its row of the
  // project tree (D-03, F-107). Enter sends `set_name`, the call the
  // assistant makes too, as one undo step, and so does a click elsewhere.
  // Escape leaves the name as it is. A name that is taken waits in the field.
  // Left empty, the thing is called after its id again.
  import { getContext, onMount, tick, untrack } from 'svelte';
  import type { EditResult } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { lockedBy } from '../lib/menu/design-bar';
  import { NAME_MAX, nameTaken, readable, tidied } from '../lib/names.svelte';
  import { nameOf } from '../lib/rename';
  import type { Named, View } from '../lib/view.svelte';
  import EditResultLine from './EditResultLine.svelte';

  let { target, onend }: {
    target: Named;
    /** The field is gone after a key, so its row takes the focus back. */
    onend: () => void;
  } = $props();

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');
  const uid = $props.id();

  const mine = untrack(() => target);
  const was = nameOf(mine);
  /** The name its id reads as. */
  const own = readable(mine.feature ?? mine.part);
  let text = $state(was);
  let field = $state<HTMLInputElement>();
  let sending = $state(false);
  let refused = $state.raw<EditResult | null>(null);

  const name = $derived(tidied(text));
  const taken = $derived(mine.feature === null && nameTaken(core.parts, mine.part, name || own) !== null);
  const locked = $derived(lockedBy(core));
  const note = $derived.by(() => {
    if (locked) return t(locked);
    if (taken) return t('rename.taken', { name: name || own });
    return name === '' ? t('rename.empty', { name: own }) : null;
  });

  function close(keyed: boolean): void {
    // Another row may have opened its field meanwhile.
    if (view.renaming?.part === mine.part && view.renaming.feature === mine.feature) view.renaming = null;
    if (keyed) onend();
  }

  /** Sends the name. One that cannot be waits to be mended. */
  async function save(keyed: boolean): Promise<void> {
    if (sending || taken || locked !== null) return;
    if (name === was || (name === '' && was === own)) {
      close(keyed);
      return;
    }
    sending = true;
    const { part, feature } = mine;
    const given = name === '' || name === own ? {} : { name };
    const input = { part, ...(feature === null ? {} : { id: feature }), ...given };
    const result = await core.edit('set_name', input, t('edit.rename', { name: was, to: name || own }));
    sending = false;
    refused = result && !result.ok ? result : null;
    if (result?.ok) close(keyed);
  }

  function onkeydown(event: KeyboardEvent): void {
    // The keys are the field's: the row's own would pick or edit the feature.
    event.stopPropagation();
    if (event.isComposing) return;
    if (event.key === 'Enter') void save(true);
    if (event.key === 'Escape') close(true);
  }

  // The window losing the focus is no click elsewhere.
  function onblur(): void {
    if (document.hasFocus() && view.renaming !== null) void save(false);
  }

  onMount(() => {
    // Once the palette or the menu has given its focus back.
    void tick().then(() => field?.select());
  });
</script>

<span class="rename">
  <input
    type="text"
    spellcheck="false"
    autocomplete="off"
    maxlength={NAME_MAX}
    placeholder={own}
    aria-label={t('rename.field', { name: was })}
    aria-invalid={taken}
    aria-describedby={note ? `${uid}-note` : undefined}
    readonly={sending}
    bind:value={text}
    bind:this={field}
    oninput={() => (refused = null)}
    {onkeydown}
    {onblur}
  />
  {#if note}<span id={`${uid}-note`} class={['note', taken && 'problem']} role="status">{note}</span>{/if}
  {#if refused}<EditResultLine result={refused} />{/if}
</span>

<style>
  .rename {
    display: block;
    flex: 1 1 100%;
    min-width: 0;
  }
  input {
    box-sizing: border-box;
    width: 100%;
    font: inherit;
    padding: 1px 5px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
  }
  .note {
    display: block;
    margin-top: 2px;
    font-size: 12px;
    font-weight: 400;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .problem {
    color: var(--bad);
  }
</style>
