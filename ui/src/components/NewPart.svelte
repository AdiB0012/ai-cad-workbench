<script lang="ts">
  // The project tree's form for a new part (F-107, F-902): its name, and the
  // `create_part` call the AI makes too. The core takes ids, so the form
  // says which one a name such as "Front wing" becomes. The new part is
  // empty: it is selected, and its row offers a shape.
  import { getContext, onMount, tick } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { lockedBy } from '../lib/menu/design-bar';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import { partId } from '../lib/menu/shapes';
  import EditResultLine from './EditResultLine.svelte';

  let { oncreated }: { oncreated: (part: string) => void } = $props();

  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');

  let name = $state('');
  let field = $state<HTMLInputElement>();
  const id = $derived(partId(name));
  const taken = $derived(core.parts.some((part) => part.id === id));
  /** What the form says about the name, if anything. */
  const note = $derived.by(() => {
    if (taken) return t('part.taken', { part: id });
    if (name.trim() === '' || id === name.trim()) return null;
    return id === '' ? t('part.noName') : t('part.named', { part: id });
  });
  const locked = $derived(lockedBy(core));
  const ready = $derived(id !== '' && !taken && locked === null && !menu.sending);
  /** The core's refusal of what the form asked for. */
  const refused = $derived.by(() => {
    const { tool, input, result } = core.answer ?? {};
    return tool === 'create_part' && (input as { part?: unknown }).part === id && result && !result.ok ? result : null;
  });

  async function add(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (!ready) return;
    const part = id;
    menu.sending = true;
    const result = await core.edit('create_part', { part }, t('edit.addPart', { part }));
    menu.sending = false;
    if (result?.ok) {
      menu.naming = false;
      await core.selectTarget({ part: { part } }, false);
      oncreated(part);
    }
  }

  function close(): void {
    menu.naming = false;
    void tick().then(() => document.querySelector<HTMLElement>('[data-action="part.new"]')?.focus());
  }

  onMount(() => {
    // Once the palette has given its focus back.
    void tick().then(() => field?.focus());
    return () => (menu.naming = false);
  });
</script>

<!-- Escape puts the form away, wherever in it the focus is. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<form onsubmit={add} onkeydown={(event) => event.key === 'Escape' && close()} aria-label={t('part.newTitle')}>
  <label>
    <span>{t('part.name')}</span>
    <input type="text" spellcheck="false" autocomplete="off" bind:value={name} bind:this={field} aria-invalid={taken} aria-describedby={note ? 'new-part-note' : undefined} />
  </label>
  {#if note}<p id="new-part-note" class:problem={taken} role="status">{note}</p>{/if}
  {#if locked}<p role="status">{t(locked)}</p>{/if}
  {#if refused}<EditResultLine result={refused} />{/if}
  <div class="row">
    <button type="submit" class="tb btn primary" disabled={!ready}>{t('part.create')}</button>
    <button type="button" class="tb btn" onclick={close}>{t('form.cancel')}</button>
  </div>
</form>

<style>
  form {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-bottom: 8px;
    padding: 8px;
    border: 1px solid var(--card-line);
    border-radius: 7px;
    background: var(--card);
  }
  label {
    display: grid;
    grid-template-columns: 48px 1fr;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--muted);
  }
  input {
    min-width: 0;
    font: inherit;
    padding: 2px 6px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
  }
  .row {
    display: flex;
    gap: 6px;
  }
  p {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .problem {
    color: var(--bad);
  }
</style>
