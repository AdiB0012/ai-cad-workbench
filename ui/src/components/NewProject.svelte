<script lang="ts">
  // What a new project starts from (F-413; docs/architecture.md, "Layouts
  // to start from"): nothing, or a layout, with its picture from above, the
  // components it has a place for and what else the build needs. The folder
  // comes last, so whoever looks around first makes none. The texts and
  // sizes are the core's, from the layout's file.
  import { getContext, onMount } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { LayoutOffer } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { locale, t } from '../lib/i18n/index.svelte';
  import { pictureOf } from '../lib/starting-layout';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';
  import Modal from './Modal.svelte';
  import Notice from './Notice.svelte';
  import Working from './Working.svelte';

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  /** `null` until the core says which there are. */
  let offers = $state.raw<LayoutOffer[] | null>(null);
  /** The layout picked, by its id; `null` for an empty project. */
  let picked = $state<string | null>(null);
  let making = $state(false);
  let failed = $state(false);

  const offer = $derived(offers?.find((one) => one.id === picked) ?? null);
  const picture = $derived(offer && pictureOf(offer));
  /** The number that stands on the picture and before the component. */
  const numbers = $derived(new Map(offer?.components.map(({ slot }, at) => [slot, at + 1])));

  let choices = $state<HTMLElement>();

  onMount(() => {
    // The question has the focus from the start, not the button that closes it.
    choices?.querySelector<HTMLElement>('input:checked')?.focus();
    void core.offeredLayouts(locale()).then((all) => {
      offers = all;
      failed = core.failure !== null && all.length === 0;
    });
  });

  /** The user's way out. A project under way is made to its end. */
  function close(): void {
    if (!making && view.dialog === 'newProject') view.closeDialog();
  }

  async function make(): Promise<void> {
    if (making) return;
    failed = false;
    making = true;
    const layout = offer && { input: { layout: offer.id, language: locale() }, label: t('edit.layout.start', { name: offer.name }) };
    const before = core.failure;
    const made = await core.pickAndCreate(t('project.pickNew'), layout);
    making = false;
    // Whoever closes the folder picker again can pick something else here.
    failed = !made && core.failure !== null && core.failure !== before;
    if (!made) return;
    close();
    // Its planes, axes and places are to be seen there, and no part is.
    if (layout) actions.run('mode.assemble');
  }

  $effect.pre(() => {
    const removes = [
      actions.register({ id: 'project.new.close', label: () => 'layouts.close', palette: false, enabled: () => !making, run: close }),
      actions.register({ id: 'project.new.cancel', label: () => 'form.cancel', palette: false, enabled: () => !making, run: close }),
      actions.register({ id: 'project.new.make', label: () => 'layouts.make', palette: false, enabled: () => !making, run: () => void make() }),
    ];
    return () => removes.forEach((remove) => remove());
  });
</script>

{#snippet choice(id: string | null, name: string, about: string)}
  <label class="option" class:on={picked === id}>
    <input type="radio" name="new-project" value={id ?? ''} checked={picked === id} disabled={making} onchange={() => (picked = id)} />
    <span class="what">
      <span class="name">{name}</span>
      <span class="detail">{about}</span>
    </span>
  </label>
{/snippet}

<Modal labelledby="new-project-title" onclose={close} class="new-project">
  <div class="frame">
    <header>
      <div class="words">
        <h2 id="new-project-title">{t('layouts.newProject')}</h2>
        <p>{t('layouts.about')}</p>
      </div>
      <ActionButton id="project.new.close"><Icon name="close" /></ActionButton>
    </header>
    <div class="body">
      <div class="choices" role="radiogroup" bind:this={choices} aria-labelledby="new-project-title">
        {@render choice(null, t('layouts.empty'), t('layouts.emptyAbout'))}
        {#each offers ?? [] as one (one.id)}{@render choice(one.id, one.name, one.about)}{/each}
      </div>
      {#if offer}
        <section class="offer" aria-label={offer.name} data-testid="layout-offer">
          {#if picture}
            <figure>
              <svg viewBox={picture.viewBox} role="img" aria-label={t('layouts.picture', { name: offer.name })}>
                {#each picture.boxes as { kind, slot, x, y, width, height }, at (at)}
                  <rect class={kind} {x} {y} {width} {height} rx={kind === 'tyre' ? 8 : kind === 'plate' ? 6 : 2} />
                  {#if slot !== null}<text x={x + width / 2} y={y + height / 2} dy="0.36em">{numbers.get(slot)}</text>{/if}
                {/each}
              </svg>
              <figcaption>{t('layouts.fromAbove')}</figcaption>
            </figure>
          {/if}
          <h3>{t('layouts.bought')}</h3>
          <ol>
            {#each offer.components as component (component.slot)}
              <li>
                <span class="number" aria-hidden="true">{numbers.get(component.slot)}</span>
                <span class="for">{component.name}</span>
                <span class="which">{component.proposed ?? t('layouts.yours')}</span>
              </li>
            {/each}
          </ol>
          <p class="note">{t('layouts.boughtNote')}</p>
          {#if offer.needs.length > 0}
            <h3>{t('layouts.needs')}</h3>
            <ul>{#each offer.needs as need (need)}<li>{need}</li>{/each}</ul>
          {/if}
          {#if offer.sources.length > 0}
            <details>
              <summary>{t('layouts.sources')}</summary>
              <ul class="sources">
                {#each offer.sources as source (source.url)}<li>{source.title}<br /><span class="url">{source.url}</span></li>{/each}
              </ul>
            </details>
          {/if}
        </section>
      {/if}
    </div>
    <footer>
      {#if failed && core.failure}<div class="failed"><Notice failure={core.failure} dismiss={false} /></div>{/if}
      <Working busy={making && core.pending > 0} />
      <ActionButton id="project.new.cancel" variant="text" tone="secondary" />
      <ActionButton id="project.new.make" variant="text" tone="primary" />
    </footer>
  </div>
</Modal>

<style>
  :global(.modal.new-project) {
    width: min(900px, calc(100vw - 32px));
    max-width: none;
    max-height: calc(100vh - 48px);
    overflow: hidden;
  }
  .frame {
    display: flex;
    flex-direction: column;
    max-height: calc(100vh - 50px);
  }
  header {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 12px 10px 12px 20px;
    border-bottom: 1px solid var(--border);
  }
  .words {
    flex: 1;
    min-width: 0;
  }
  h2 {
    margin: 0;
    font-size: 16px;
    font-weight: 600;
  }
  header p {
    margin: 2px 0 0;
    color: var(--muted);
  }
  .body {
    flex: 1;
    min-height: 0;
    overflow: auto;
    display: flex;
    flex-wrap: wrap;
    gap: 16px 20px;
    padding: 16px 20px;
  }
  .choices {
    flex: 1 1 260px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .option {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: 7px;
    background: var(--well);
    cursor: pointer;
  }
  .option.on {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .option input {
    margin: 2px 0 0;
    accent-color: var(--accent);
  }
  .option:has(input:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .option input:focus-visible {
    outline: none;
  }
  .what {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .name {
    font-weight: 600;
  }
  .detail {
    font-size: 12px;
    color: var(--muted);
  }
  .offer {
    flex: 2 1 400px;
    min-width: 0;
  }
  figure {
    margin: 0;
  }
  svg {
    display: block;
    width: 100%;
    border: 1px solid var(--card-line);
    border-radius: 9px;
    background: var(--viewport);
  }
  rect {
    stroke: var(--edge);
    stroke-width: 1.2;
  }
  .plate {
    fill: var(--card);
  }
  .axle {
    fill: var(--model);
  }
  .tyre {
    fill: var(--model-edge);
  }
  .gear {
    fill: var(--cut-gear);
  }
  .slot {
    fill: var(--accent-soft);
    stroke: var(--accent);
  }
  text {
    fill: var(--text);
    font-size: 15px;
    font-weight: 600;
    text-anchor: middle;
  }
  figcaption {
    margin-top: 4px;
    font-size: 12px;
    color: var(--muted);
  }
  h3 {
    margin: 14px 0 4px;
    font-size: 13px;
    font-weight: 600;
  }
  ol,
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  ol li {
    display: flex;
    align-items: baseline;
    gap: 8px;
    padding: 3px 0;
    border-top: 1px solid var(--divider);
  }
  .number {
    flex: none;
    width: 18px;
    border: 1px solid var(--accent);
    border-radius: 4px;
    background: var(--accent-soft);
    font-size: 11px;
    font-weight: 600;
    text-align: center;
  }
  .for {
    flex: 0 0 130px;
  }
  .which {
    flex: 1;
    min-width: 0;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  ul li {
    padding-left: 12px;
    text-indent: -12px;
  }
  ul li::before {
    content: '•';
    display: inline-block;
    width: 12px;
    text-indent: 0;
  }
  .note {
    margin: 4px 0 0;
    font-size: 12px;
    color: var(--muted);
  }
  details {
    margin-top: 12px;
    font-size: 12px;
  }
  summary {
    cursor: pointer;
    color: var(--muted);
  }
  .sources li {
    margin-top: 4px;
  }
  .url {
    color: var(--muted);
    overflow-wrap: anywhere;
    user-select: text;
  }
  footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    flex-wrap: wrap;
    gap: 8px;
    padding: 12px 20px;
    border-top: 1px solid var(--border);
  }
  .failed {
    flex: 1 1 100%;
  }
  footer :global(.btn) {
    min-height: 32px;
    padding: 5px 14px;
  }
</style>
