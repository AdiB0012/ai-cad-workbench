<script lang="ts">
  // The maker's files of a new component (F-403; docs/architecture.md, "A
  // component from its files"): a STEP file, a datasheet or both, picked or
  // dropped on the window. The core measures the one at once; the assistant
  // reads the other only once the user says so, since its pages then go to
  // the model. What they hold fills in the form beside this card. Names,
  // quotes and values are text from outside: they show as text (F-810).
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { readsAt } from '../lib/component-files';
  import { limitNote } from '../lib/costs';
  import { looseLines, sideText } from '../lib/component-text';
  import type { ComponentFileCommand, Commands, Failure } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { failureMessage, t, type MessageKey } from '../lib/i18n/index.svelte';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';

  const {
    editable,
    unchecked,
    onall,
  }: {
    editable: boolean;
    /** How many values read from a picture wait for the user's look. */
    unchecked: number;
    /** The user takes every value read from a picture. */
    onall: () => void;
  } = $props();

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');

  const files = $derived(core.componentFiles);
  const step = $derived(files.step_file);
  const sheet = $derived(files.datasheet);
  const loose = $derived(looseLines(files.loose));
  const side = $derived(step?.sides[step.side] ?? null);
  const reader = $derived(readsAt(core.models));
  const model = $derived(core.chat.model);

  let picking = $state(false);
  /** Why the core refused the last command; what it says of a file is in the slice. */
  let failure = $state.raw<Failure | null>(null);

  async function send<C extends ComponentFileCommand>(command: C, args?: Commands[C]['args']): Promise<void> {
    failure = null;
    failure = await core.fileCommand(command, args);
  }

  async function pick(): Promise<void> {
    picking = true;
    await send('component_files_pick', { title: t('components.files.pickTitle'), filter: t('components.files.pickKinds') });
    picking = false;
  }

  /** How far the assistant is with the datasheet. */
  const progress = $derived.by((): string | null => {
    if (!sheet) return null;
    const params = { model: sheet.read_by ?? '', found: String(sheet.found) };
    switch (sheet.state) {
      case 'opening':
        return t('components.files.opening');
      case 'waiting':
        return t('components.files.pages', { count: String(sheet.pages) });
      case 'reading':
        return t('components.files.reads', params);
      case 'read':
        return t(sheet.found === 0 ? 'components.files.foundNone' : 'components.files.found', params);
      case 'stopped':
        return t('components.files.stopped', params);
      case 'limit':
        return t('components.files.ended', params);
      default:
        return null;
    }
  });
  const readable = $derived(sheet !== null && !['opening', 'closed', 'reading'].includes(sheet.state));

  // Every button is a registered action (NF-20).
  $effect.pre(() => {
    const add = (id: string, label: () => MessageKey, more: Omit<Parameters<Actions['register']>[0], 'id' | 'label'>) =>
      actions.register({ id, label, palette: false, ...more });
    const removes = [
      add('components.files.pick', () => (step || sheet ? 'components.files.pickMore' : 'components.files.pick'), {
        enabled: () => editable && !picking,
        run: () => void pick(),
      }),
      add('components.files.read', () => (sheet && sheet.state !== 'waiting' ? 'components.files.readAgain' : 'components.files.read'), {
        title: () => 'components.files.readTitle',
        params: () => ({ model: model ?? '' }),
        enabled: () => editable && readable && model !== null,
        why: () => (model === null ? 'components.files.noModel' : null),
        run: () => void send('component_datasheet_read'),
      }),
      add('components.files.stop', () => 'components.files.stop', {
        title: () => 'components.files.stopTitle',
        run: () => void send('component_datasheet_stop'),
      }),
      add('components.files.removeStep', () => 'components.files.remove', {
        params: () => ({ name: step?.name ?? '' }),
        enabled: () => editable,
        run: () => void send('component_files_remove', { which: 'step_file' }),
      }),
      add('components.files.removeSheet', () => 'components.files.remove', {
        params: () => ({ name: sheet?.name ?? '' }),
        enabled: () => editable,
        run: () => void send('component_files_remove', { which: 'datasheet' }),
      }),
      add('components.files.useAll', () => 'components.files.useAll', {
        title: () => 'components.files.useAllTitle',
        params: () => ({ count: String(unchecked) }),
        enabled: () => editable,
        run: onall,
      }),
    ];
    return () => removes.forEach((r) => r());
  });
</script>

{#snippet problem(why: Failure, name?: string)}
  <p class="bad" role="alert">{name ? `${name}: ` : ''}{failureMessage(why.code)}{#if why.code !== 'component_file_kind' && why.code !== 'component_file_second'}<span class="detail">{why.detail}</span>{/if}</p>
{/snippet}

<section class="card files" class:over={files.over} aria-labelledby="component-files">
  <h4 id="component-files">{t('components.files.title')}</h4>
  {#if files.over}
    <p>{t('components.files.drop')}</p>
  {:else if !step && !sheet}
    <p class="note">{t('components.files.hint')}</p>
  {/if}

  {#if step}
    <div class="file" role="group" aria-label={step.name}>
      <div class="name"><Icon name="component" size={15} /><span>{step.name}</span><ActionButton id="components.files.removeStep"><Icon name="close" size={13} /></ActionButton></div>
      {#if step.state === 'reading'}
        <p role="status">{t('components.files.measuring')}</p>
      {:else if step.error}
        {@render problem(step.error)}
      {:else}
        {#if step.sides.length === 1}
          <p role="status">{t('components.files.measured')}</p>
        {:else}
          <label class="side">
            {t('components.files.side')}
            <select disabled={!editable} bind:value={() => String(step.side), (next) => void send('component_files_side', { side: Number(next) })}>
              {#each step.sides as one, i (i)}<option value={String(i)}>{i + 1}: {sideText(one)}</option>{/each}
            </select>
          </label>
        {/if}
        {#if side?.shaft_aside}<p class="note">{t('components.files.shaftAside')}</p>{/if}
        {#if side?.odd_holes}<p class="note">{t(side.odd_holes === 1 ? 'components.files.oddHole' : 'components.files.oddHoles', { count: String(side.odd_holes) })}</p>{/if}
      {/if}
    </div>
  {/if}

  {#if sheet}
    <div class="file" role="group" aria-label={sheet.name}>
      <div class="name"><Icon name="page" size={15} /><span>{sheet.name}</span><ActionButton id="components.files.removeSheet"><Icon name="close" size={13} /></ActionButton></div>
      {#if progress}<p role="status">{progress}</p>{/if}
      {#if sheet.limit}<p class="bad">{limitNote(sheet.limit)}</p>{/if}
      {#if sheet.error}{@render problem(sheet.error)}{/if}
      {#if sheet.state === 'reading'}
        <div class="acts"><ActionButton id="components.files.stop" variant="text" tone="secondary" /></div>
      {:else if readable}
        <div class="acts">
          <ActionButton id="components.files.read" variant="text" tone={sheet.state === 'waiting' ? 'primary' : 'secondary'} />
          {#if unchecked > 1}<ActionButton id="components.files.useAll" variant="text" tone="secondary" />{/if}
        </div>
        {#if model === null}
          <p class="note">{t('components.files.noModel')}</p>
        {:else if sheet.state !== 'read'}
          <p class="note">{reader === 'here' ? t('components.files.staysHere') : t('components.files.goesTo', { provider: reader })}</p>
        {/if}
      {/if}
    </div>
  {/if}

  {#if files.refused}{@render problem(files.refused.error, files.refused.name)}{/if}
  {#if failure}{@render problem(failure)}{/if}
  <div class="acts"><ActionButton id="components.files.pick" variant="text" tone={step || sheet ? undefined : 'secondary'} /></div>

  {#if loose.length > 0}
    <div>
      <h5 id="component-loose">{t('components.files.loose')}</h5>
      <ul aria-labelledby="component-loose">
        {#each loose as { label, value, place }, i (i)}
          <li>{label}: {value}<span class="detail">{place}</span></li>
        {/each}
      </ul>
    </div>
  {/if}
</section>

<style>
  .files {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px 14px;
  }
  .files.over {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  h4,
  h5 {
    margin: 0;
    font-size: 13px;
    font-weight: 600;
  }
  h5 {
    font-size: 12px;
  }
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .note,
  .detail {
    font-size: 12px;
    color: var(--muted);
  }
  .detail {
    display: block;
    overflow-wrap: anywhere;
  }
  .bad {
    color: var(--bad);
  }
  .file {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--sunken);
  }
  .name {
    display: flex;
    align-items: center;
    gap: 7px;
    font-weight: 500;
  }
  .name span {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .name :global(svg) {
    flex: none;
    color: var(--muted);
  }
  .acts {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .side {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12px;
    color: var(--muted);
  }
  select {
    box-sizing: border-box;
    width: 100%;
    height: 28px;
    padding: 3px 8px;
    font: inherit;
    font-size: 13px;
    color: var(--text);
    background: var(--card);
    border: 1px solid var(--input-border);
    border-radius: 6px;
  }
  ul {
    margin: 4px 0 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 12px;
  }
</style>
