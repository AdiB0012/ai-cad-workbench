<script lang="ts">
  // A size of the model, typed where it stands (F-107, F-109;
  // docs/architecture.md, "Sizes on the model"). The first Enter asks the
  // core what the value would make and shows it as a ghost, the second keeps
  // it as one undo step, through the tool the feature's form takes. Escape
  // leaves it, and nothing has changed. A size that is a parameter's says so:
  // the new value goes to the parameter, and so to everything that uses it,
  // or to this feature alone. A refusal shows here and the field stays open.
  import { getContext, onMount } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { EditResult } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import type { OnModel } from '../lib/edit/on-model.svelte';
  import { isNumber, ownSizeName, sizeCall, startText, type OwnSize } from '../lib/edit/own-size';
  import { usersOf } from '../lib/edit/parameters';
  import { t } from '../lib/i18n/index.svelte';
  import { lockedBy } from '../lib/menu/design-bar';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import { fullName } from '../lib/names.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import Icon from './Icon.svelte';
  import Working from './Working.svelte';

  let {
    size,
    onModel,
    onclose,
  }: {
    size: OwnSize;
    onModel: OnModel;
    /** The field is done with, by a key or a button of its own. */
    onclose: () => void;
  } = $props();

  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');
  const actions = getContext<Actions>('actions');
  const id = $props.id();
  // svelte-ignore state_referenced_locally
  const tried = onModel.open?.tried ?? null;

  /** Whether the value is for this feature alone, though the size is a parameter's. */
  let here = $state(false);
  /** What the user typed; until then the field holds the size as it is. */
  let typed = $state<string | null>(tried?.text ?? null);
  const start = $derived(startText(size, here));
  const text = $derived(typed ?? start);
  const features = $derived(core.parts.find((p) => p.id === size.part)?.features ?? []);
  const call = $derived(sizeCall(size, text, here, features, core.parameters));
  const key = $derived(JSON.stringify(call));
  /** Whether the field says what holds already. A size taken off its parameter is another, also with the same number. */
  const same = $derived(!here && text.trim() === start);
  const users = $derived(size.parameter ? usersOf(size.parameter.used_by) : []);

  /** The value the last Enter was about: the next one keeps it. */
  // svelte-ignore state_referenced_locally
  let asked = $state<string | null>(tried ? key : null);
  /** The core's answer to it. */
  // svelte-ignore state_referenced_locally
  let answer = $state.raw<EditResult | null>(tried?.result ?? null);
  const locked = $derived(lockedBy(core) !== null);
  let field = $state<HTMLInputElement>();
  let gone = false;

  $effect.pre(() =>
    actions.register({
      id: 'size.leave',
      label: () => 'form.cancel',
      title: () => 'size.leave',
      palette: false,
      run: () => onclose(),
    }),
  );

  // Another value was never previewed.
  $effect(() => {
    if (asked === null || asked === key || onModel.sending) return;
    asked = null;
    answer = null;
    menu.draft = null;
  });

  onMount(() => {
    field?.focus({ preventScroll: true });
    field?.select();
    return () => (gone = true);
  });

  async function onsubmit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (!call || locked || onModel.sending) return;
    if (same) {
      onclose();
    } else if (asked === key) {
      await keep();
    } else {
      asked = key;
      answer = null;
      const { tool, input } = call;
      const draft = await core.previewAll([{ tool, input }]);
      if (gone || asked !== key || onModel.sending) return;
      menu.draft = draft?.preview ?? null;
      answer = draft?.result ?? null;
      // Nothing answered, so the next Enter asks again.
      if (draft === null) asked = null;
    }
  }

  async function keep(): Promise<void> {
    if (!call) return;
    const value = isNumber(text) ? Number(text.trim().replace(',', '.')) : null;
    const result = await onModel.send(size, call, value);
    if (gone) return;
    if (result?.ok) {
      onclose();
      return;
    }
    menu.draft = null;
    answer = result;
    // Nothing answered, so the next Enter asks again.
    if (result === null) asked = null;
  }

  // Of an answer that is no refusal, the ghost says what changes: only its notes are left to tell.
  const told = $derived(answer && (answer.ok ? { ...answer, measure: {}, rebuilt: [], moves: [] } : answer));
</script>

<!-- Escape leaves the field, wherever in it the focus is. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<form
  {onsubmit}
  aria-label={t('size.form', { what: ownSizeName(size), feature: fullName(size.part, size.feature) })}
  onkeydown={(event) => {
    if (event.key !== 'Escape' || event.isComposing) return;
    event.preventDefault();
    event.stopPropagation();
    onclose();
  }}
>
  <div class="head">
    <label for={`${id}-value`}>{ownSizeName(size)}</label>
    <ActionButton id="size.leave"><Icon name="close" size={12} /></ActionButton>
  </div>
  <div class="line">
    {#if size.parameter && !here}<span class="parameter">{size.parameter.name} =</span>{/if}
    <input
      id={`${id}-value`}
      type="text"
      spellcheck="false"
      autocomplete="off"
      title={t('form.quantityTitle')}
      aria-invalid={answer !== null && !answer.ok}
      disabled={locked}
      value={text}
      oninput={(event) => (typed = event.currentTarget.value)}
      bind:this={field}
    />
    {#if isNumber(text)}<span class="unit">{size.unit === 'deg' ? '°' : 'mm'}</span>{/if}
    <button type="submit" class={['tb', 'btn', { primary: asked === key && answer?.ok }]} disabled={locked || onModel.sending}>
      {t(asked === key ? 'size.apply' : 'size.preview')}
    </button>
  </div>
  {#if size.parameter}
    {@const { name } = size.parameter}
    <fieldset>
      <legend class="hidden">{t('size.scope')}</legend>
      <label><input type="radio" name={`${id}-scope`} checked={!here} onchange={() => ([here, typed] = [false, null])} />{t('size.everywhere', { name })}</label>
      <p class="users" title={users.join(', ')}>{users.join(', ')}</p>
      <label><input type="radio" name={`${id}-scope`} checked={here} onchange={() => ([here, typed] = [true, null])} />{t('size.here')}</label>
    </fieldset>
  {/if}
  {#if told}<EditResultLine result={told} />{/if}
  {#if asked === key && answer?.ok}<p class="again" role="status">{t('size.again')}</p>{/if}
  <Working busy={onModel.sending || (asked === key && answer === null)} />
</form>

<style>
  form {
    box-sizing: border-box;
    width: 236px;
    padding: 6px 8px 8px 10px;
    font-size: 12px;
    white-space: normal;
  }
  .head,
  .line {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .head {
    justify-content: space-between;
    margin-bottom: 2px;
    color: var(--muted);
  }
  .head label {
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  .head :global(.ib) {
    flex: none;
    width: 22px;
    height: 22px;
  }
  .line {
    flex-wrap: wrap;
  }
  .line input {
    flex: 1;
    min-width: 0;
    box-sizing: border-box;
    font: inherit;
    font-variant-numeric: tabular-nums;
    padding: 3px 6px;
    border: 1px solid var(--card-line);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
  }
  .line input[aria-invalid='true'] {
    border-color: var(--bad);
  }
  .line .btn {
    flex: none;
  }
  /* A row of its own, so that a long name leaves the number its room. */
  .parameter {
    flex: 1 0 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--accent);
  }
  .unit {
    color: var(--muted);
  }
  fieldset {
    margin: 8px 0 0;
    padding: 0;
    border: 0;
    min-width: 0;
  }
  fieldset label {
    display: flex;
    align-items: baseline;
    gap: 6px;
    overflow-wrap: anywhere;
  }
  fieldset input {
    margin: 0;
    flex: none;
    translate: 0 2px;
  }
  .users {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    margin: 1px 0 5px 19px;
    overflow: hidden;
    color: var(--muted);
  }
  .again {
    margin: 6px 0 0;
    color: var(--muted);
  }
  .hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
</style>
