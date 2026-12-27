<script lang="ts">
  // The form of the Versions tab that asks for a name (F-114): for a version
  // of the project as it is, for a new variant, or another one for either.
  // Enter sends it and Escape closes it.
  import { getContext, tick, untrack } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import type { Actions } from '../lib/actions';
  import type { EditResult } from '../lib/core';
  import { t } from '../lib/i18n/index.svelte';
  import { lockedBy } from '../lib/menu/design-bar';
  import { NAME_MAX, tidied } from '../lib/names.svelte';
  import { variantName, variantTaken, versionName } from '../lib/versions';
  import type { Naming, View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';

  let { naming }: { naming: Naming } = $props();

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');
  const uid = $props.id();

  const { versions } = $derived(core);
  /** The version or the variant the form is about, by its name; `null` for the project as it is. */
  const about = $derived.by(() => {
    if (naming.kind === 'keep' || (naming.kind === 'start' && naming.from === null)) return null;
    if (naming.kind === 'variant') return variantName(versions.variants.find((v) => v.id === naming.id) ?? { name: null });
    const id = naming.kind === 'start' ? naming.from : naming.id;
    const version = versions.versions.find((v) => v.id === id);
    return version ? versionName(version) : null;
  });
  const label = $derived.by(() => {
    if (naming.kind === 'keep') return t('versions.field.keep');
    if (naming.kind === 'start') return about === null ? t('versions.field.start') : t('versions.field.startFrom', { name: about });
    return t('versions.field.rename', { name: about ?? '' });
  });

  let text = $state('');
  let sending = $state(false);
  let refused = $state.raw<EditResult | null>(null);
  let field = $state<HTMLInputElement>();
  // Another button of the tab turns the open form to something else.
  $effect.pre(() => {
    const now = naming;
    untrack(() => {
      refused = null;
      const given = now.kind === 'version' ? versions.versions.find((v) => v.id === now.id)?.name : now.kind === 'variant' ? about : null;
      text = given ?? '';
      void tick().then(() => field?.select());
    });
  });

  const name = $derived(tidied(text));
  const ofVariant = $derived(naming.kind === 'start' || naming.kind === 'variant');
  const taken = $derived(ofVariant && name !== '' && variantTaken(core, naming.kind === 'variant' ? naming.id : null, name));
  const note = $derived.by(() => {
    const locked = ofVariant ? lockedBy(core) : null;
    if (locked) return t(locked);
    return taken ? t('versions.taken', { name }) : null;
  });

  function close(): void {
    if (view.naming === naming) view.naming = null;
  }

  async function send(): Promise<void> {
    if (name === '' || note !== null || sending) return;
    const now = naming;
    const calledNow = about ?? '';
    sending = true;
    refused = null;
    let done: boolean;
    if (now.kind === 'keep') done = await core.run('version_keep', { name });
    else if (now.kind === 'version') done = await core.run('version_rename', { id: now.id, name });
    else {
      const result =
        now.kind === 'start'
          ? await core.edit('start_variant', { name, ...(now.from === null ? {} : { from: now.from }) }, t('versions.did.start', { name }))
          : await core.edit('change_variant', { variant: now.id, name }, t('versions.did.rename', { name: calledNow, to: name }));
      done = result?.ok ?? false;
      if (view.naming === now && result && !result.ok) refused = result;
    }
    sending = false;
    if (done && view.naming === now) view.naming = null;
  }

  $effect.pre(() => {
    const removes = [
      actions.register({
        id: 'naming.send',
        label: () => (naming.kind === 'keep' ? 'versions.keepNow' : naming.kind === 'start' ? 'versions.startNow' : 'versions.renameNow'),
        palette: false,
        enabled: () => name !== '' && note === null && !sending,
        run: () => void send(),
      }),
      actions.register({ id: 'naming.cancel', label: () => 'form.cancel', palette: false, run: close }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  function onkeydown(event: KeyboardEvent): void {
    event.stopPropagation();
    if (event.isComposing) return;
    if (event.key === 'Enter') {
      event.preventDefault();
      void send();
    }
    if (event.key === 'Escape') close();
  }
</script>

<div class="form" role="group" aria-label={label}>
  <label for={uid}>{label}</label>
  <div class="line">
    <input
      id={uid}
      type="text"
      autocomplete="off"
      spellcheck="false"
      maxlength={NAME_MAX}
      placeholder={t(ofVariant ? 'versions.field.variantExample' : 'versions.field.versionExample')}
      aria-invalid={taken}
      aria-describedby={note ? `${uid}-note` : undefined}
      readonly={sending}
      bind:value={text}
      bind:this={field}
      oninput={() => (refused = null)}
      {onkeydown}
    />
    <ActionButton id="naming.cancel" variant="text" tone="secondary" />
    <ActionButton id="naming.send" variant="text" tone="primary" />
  </div>
  {#if naming.kind === 'start'}<p class="hint">{t('versions.startHint')}</p>{/if}
  {#if note}<p id={`${uid}-note`} class={['hint', { problem: taken }]} role="status">{note}</p>{/if}
  {#if refused}<EditResultLine result={refused} />{/if}
</div>

<style>
  .form {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin: 6px 0;
    padding: 8px 10px;
    border: 1px solid var(--card-line);
    border-radius: 8px;
    background: var(--card);
  }
  label {
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  .line {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  input {
    box-sizing: border-box;
    flex: 1 1 200px;
    min-width: 0;
    max-width: 360px;
    padding: 5px 8px;
    font: inherit;
    color: var(--text);
    background: var(--card);
    border: 1px solid var(--input-border);
    border-radius: 6px;
  }
  .hint {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .problem {
    color: var(--bad);
  }
</style>
