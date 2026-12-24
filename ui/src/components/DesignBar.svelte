<script lang="ts">
  // The Design tool bar above the model, as the mockups draw it (spec
  // section 7, "Modes"; docs/architecture.md, "Design tool bar"). The form
  // of the button in use is DesignForm.
  import { t } from '../lib/i18n/index.svelte';
  import { DESIGN_BUTTONS } from '../lib/menu/design-bar';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';
</script>

<div class="row">
  <div class="bar" role="toolbar" aria-label={t('design.tools')}>
    {#each DESIGN_BUTTONS as id (id)}
      <ActionButton id={`design.${id}`} variant="text">
        <span class="icon"><Icon name={id} size={14} /></span>{t(`design.${id}`)}
      </ActionButton>
    {/each}
  </div>
</div>

<style>
  /* In the middle of the view where there is room, and never under the view
     menu, which has the last column's least width. */
  .row {
    flex: none;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(118px, 1fr);
  }
  .bar {
    grid-column: 2;
    pointer-events: auto;
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
    padding: 3px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    box-shadow: var(--elev-2);
  }
  .bar :global(.tb) {
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 5px 6px;
  }
  .bar :global(.tb[aria-pressed='true']) {
    background: var(--accent-soft);
    color: var(--accent);
  }
  .icon {
    display: none;
    color: var(--muted);
  }
  .bar :global(.tb[aria-pressed='true'] .icon) {
    color: inherit;
  }
  /* A narrow view keeps the names, as the mockup shows them. The German ones are longer. */
  @container (min-width: 800px) {
    .icon {
      display: flex;
    }
    .icon:lang(de) {
      display: none;
    }
  }
  @container (min-width: 865px) {
    .bar:not(:lang(de)) :global(.tb) {
      padding: 5px 9px;
    }
  }
  @container (min-width: 910px) {
    .icon:lang(de) {
      display: flex;
    }
  }
  @container (min-width: 965px) {
    .bar :global(.tb) {
      padding: 5px 9px;
    }
  }
</style>
