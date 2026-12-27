<script lang="ts">
  // The gallery of ready-made parts to start from (ACW-150;
  // docs/architecture.md, "Ready-made parts"): a card for each, with a
  // picture of the part its form starts with. A card opens the form beside
  // the view.
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { t } from '../lib/i18n/index.svelte';
  import { READY_PARTS, readyPicture } from '../lib/ready';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';
  import Modal from './Modal.svelte';

  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');

  const close = () => view.closeDialog();

  $effect.pre(() => actions.register({ id: 'ready.close', label: () => 'ready.close', palette: false, run: close }));
</script>

<Modal labelledby="ready-title" class="gallery" onclose={close}>
  <header>
    <div class="words">
      <h2 id="ready-title">{t('ready.open')}</h2>
      <p>{t('ready.about')}</p>
    </div>
    <ActionButton id="ready.close"><Icon name="close" /></ActionButton>
  </header>
  <ul>
    {#each READY_PARTS as id (id)}
      {@const action = actions.get(`ready.${id}`)}
      {@const enabled = action.enabled?.() ?? true}
      {@const why = enabled ? null : action.why?.()}
      <li class="card">
        <button type="button" data-action={`ready.${id}`} disabled={!enabled} title={why ? t(why) : undefined} onclick={() => actions.run(`ready.${id}`)}>
          <span class="picture"><img src={readyPicture(id)} alt="" /></span>
          <span class="name">{t(`ready.${id}`)}</span>
          <span class="what">{t(`ready.${id}.about`)}</span>
        </button>
      </li>
    {/each}
  </ul>
</Modal>

<style>
  header {
    position: sticky;
    top: 0;
    z-index: 1;
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 12px 10px 12px 20px;
    border-bottom: 1px solid var(--border);
    background: var(--panel);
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
  p {
    margin: 2px 0 0;
    color: var(--muted);
  }
  ul {
    margin: 0;
    padding: 16px 20px 20px;
    list-style: none;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(210px, 100%), 1fr));
    gap: 14px;
  }
  li {
    display: flex;
    min-width: 0;
  }
  button {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
    padding: 0 0 12px;
    border: 0;
    border-radius: 9px;
    background: none;
    color: var(--text);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  button:disabled {
    cursor: default;
    opacity: 0.5;
  }
  .card:has(button:hover:not(:disabled)) {
    border-color: var(--input-border);
    box-shadow: var(--elev-2);
  }
  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .picture {
    position: relative;
    aspect-ratio: 3 / 2;
    margin-bottom: 10px;
    border-bottom: 1px solid var(--card-line);
    border-radius: 9px 9px 0 0;
    background: var(--viewport);
  }
  img {
    position: absolute;
    inset: 12px;
    width: calc(100% - 24px);
    height: calc(100% - 24px);
    object-fit: contain;
  }
  .name,
  .what {
    margin: 0 12px;
  }
  .name {
    font-weight: 600;
  }
  .what {
    margin-top: 2px;
    font-size: 12px;
    color: var(--muted);
  }
</style>
