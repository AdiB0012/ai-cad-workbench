<script lang="ts">
  // The start page (ACW-96, after the mockup's): the projects opened last,
  // each with a picture of its model, its folder and when it was opened. One
  // click goes on with it. A project whose folder is gone stays, is marked,
  // and can be looked for or taken off the list.
  import { getContext, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { usedAt } from '../lib/chats';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { writtenAt } from '../lib/intent';
  import { recentNames } from '../lib/recent';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';
  import LastRunNotice from './LastRunNotice.svelte';
  import Notice from './Notice.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');

  /** The pictures loaded so far, by folder, each with the name of its content. */
  let pictures = $state<Record<string, { name: string; url: string }>>({});

  // What changed while another project was open, such as a stick pulled out.
  $effect(() => core.lookForRecent());

  const names = $derived(recentNames(core.recent.items));

  // A card that leaves the list takes the keyboard focus with it. The card in
  // its place gets it, so the user goes on from there.
  let list = $state<HTMLElement>();
  let focused = -1;
  $effect.pre(() => {
    void core.recent.items;
    const rows = untrack(() => [...(list?.children ?? [])]);
    focused = rows.findIndex((row) => row.contains(document.activeElement));
  });
  $effect(() => {
    void core.recent.items;
    if (focused === -1 || !list || list.contains(document.activeElement)) return;
    const row = list.children[Math.min(focused, list.children.length - 1)];
    row?.querySelector<HTMLElement>('.open')?.focus();
  });

  // A picture is asked for once, and again when the core names another.
  const asked = new Map<string, string>();
  $effect(() => {
    for (const { folder, picture: name } of core.recent.items) {
      if (name === null || asked.get(folder) === name) continue;
      asked.set(folder, name);
      void core.recentPicture(folder).then((png) => {
        if (png !== null && asked.get(folder) === name) pictures[folder] = { name, url: `data:image/png;base64,${png}` };
      });
    }
  });
</script>

<main class="page" aria-labelledby="start-title">
  <div class="inner">
    <div class="top">
      <div class="words">
        <h1 id="start-title">{t('start.title')}</h1>
        <p>{t('start.hint')}</p>
      </div>
      <div class="buttons">
        <ActionButton id="project.open" variant="text" tone="secondary" />
        <ActionButton id="project.new" variant="text" tone="primary" />
      </div>
    </div>
    {#if core.failure && view.dialog === null}<div class="failure"><Notice failure={core.failure} /></div>{/if}
    {#if core.lastRun}<div class="failure"><LastRunNotice run={core.lastRun} /></div>{/if}
    <ul bind:this={list} class="projects" aria-label={t('recent.title')}>
      {#each core.recent.items as item, i (item.folder)}
        {@const { folder, name, missing } = item}
        {@const opening = core.openingRecent === folder}
        {@const picture = pictures[folder]}
        <li class="card" class:missing>
          <!-- Names and folders can come from someone else's project: they show as text (F-810). -->
          <button
            type="button"
            class="open"
            data-action={`recent.open.${folder}`}
            aria-label={t(missing ? 'recent.openMissing' : 'recent.open', { name: names.get(folder) ?? name })}
            aria-describedby={`recent-folder-${i} recent-when-${i}`}
            aria-busy={opening}
            aria-disabled={core.openingRecent !== null}
            title={folder}
            onclick={() => actions.run(`recent.open.${folder}`)}
          >
            <span class="picture">
              {#if picture}
                <img src={picture.url} alt="" data-picture={picture.name} />
              {:else}
                <span class="none"><Icon name="cube" size={28} /></span>
              {/if}
            </span>
            <span class="name">{name}</span>
            <span id={`recent-folder-${i}`} class="folder">{folder}</span>
            <span id={`recent-when-${i}`} class="when" title={writtenAt(item.opened_at)}>
              {#if opening}{t('recent.opening')}{:else if missing}<span class="gone">{t('recent.missing')}</span>{:else}{t('recent.openedAt', { when: usedAt(item.opened_at) })}{/if}
            </span>
          </button>
          {#if missing}
            <div class="find"><ActionButton id={`recent.find.${folder}`} variant="text" tone="secondary">{t('recent.findShort')}</ActionButton></div>
          {/if}
          <div class="remove"><ActionButton id={`recent.remove.${folder}`}><Icon name="close" size={14} /></ActionButton></div>
        </li>
      {/each}
    </ul>
    {#if core.recent.error}<p class="note" title={core.recent.error}>{t('recent.notKept')}</p>{/if}
  </div>
</main>

<style>
  /* Over the panels and the viewport, which the window hides meanwhile. */
  .page {
    position: absolute;
    inset: 0;
    z-index: 1;
    visibility: visible;
    overflow: auto;
    background: var(--bg);
  }
  .inner {
    max-width: 1240px;
    box-sizing: border-box;
    margin: 0 auto;
    padding: 36px 24px 40px;
    display: flex;
    flex-direction: column;
    gap: 28px;
  }
  .top {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    justify-content: space-between;
    gap: 16px;
  }
  h1 {
    margin: 0;
    font-size: 26px;
    font-weight: 600;
    letter-spacing: -0.01em;
  }
  .words p {
    margin: 6px 0 0;
    color: var(--muted);
  }
  .buttons {
    display: flex;
    gap: 8px;
  }
  .buttons :global(.tb.btn) {
    min-height: 36px;
    padding: 0 16px;
  }
  .failure {
    max-width: 560px;
  }
  .projects {
    margin: 0;
    padding: 0;
    list-style: none;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(260px, 100%), 1fr));
    gap: 16px;
  }
  .card {
    position: relative;
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .open {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    padding: 0 0 8px;
    border: 0;
    border-radius: 9px;
    background: none;
    color: var(--text);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .card:has(.open:hover:not([aria-disabled='true'])) {
    border-color: var(--input-border);
    box-shadow: var(--elev-2);
  }
  .open:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .open[aria-disabled='true'] {
    cursor: default;
  }
  .picture {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    aspect-ratio: 16 / 9;
    margin-bottom: 10px;
    border-bottom: 1px solid var(--card-line);
    border-radius: 9px 9px 0 0;
    background: var(--viewport);
    overflow: hidden;
  }
  .picture img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  .none {
    color: var(--muted);
    opacity: 0.5;
  }
  .missing .picture img {
    opacity: 0.35;
    filter: grayscale(1);
  }
  .name,
  .folder,
  .when {
    margin: 0 14px;
  }
  .name {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .missing .name {
    color: var(--muted);
  }
  /* The end of a path says more than its start, so a long one wraps. */
  .folder {
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    line-clamp: 2;
    -webkit-line-clamp: 2;
    overflow: hidden;
  }
  .when {
    margin-top: auto;
    min-height: 30px;
    display: flex;
    align-items: center;
    font-size: 12px;
    color: var(--muted);
  }
  .gone {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--text);
  }
  .gone::before {
    content: '';
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--warn);
  }
  /* Beside the words, so a card with it is no taller than its neighbours. */
  .find {
    position: absolute;
    right: 8px;
    bottom: 8px;
  }
  .remove {
    position: absolute;
    top: 6px;
    right: 6px;
  }
  /* Out of the picture's way until the pointer or the focus is on the card. */
  @media (hover: hover) {
    .card:not(.missing, :hover, :focus-within) .remove {
      opacity: 0;
    }
  }
  .remove :global(.ib) {
    background: var(--card);
    color: var(--muted);
  }
  .note {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
  }
</style>
