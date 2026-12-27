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
     menu, which has the last column's least width: its longest name is
     "Ansicht: Rechts". */
  .row {
    flex: none;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(144px, 1fr);
  }
  .bar {
    grid-column: 2;
    pointer-events: auto;
    display: flex;
    flex-wrap: wrap;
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
    padding: 5px;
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
  /* A narrow view keeps the names, as the mockup shows them. The German ones
     are longer: they are smaller and stand closer, so that the window's first
     size has them in one row, whatever font the system brings. */
  .bar:lang(de) :global(.tb) {
    padding: 5px 4px;
    font-size: 12px;
  }
  @container (min-width: 880px) {
    .bar:lang(de) :global(.tb) {
      padding: 5px;
      font-size: inherit;
    }
  }
  @container (min-width: 940px) {
    .icon {
      display: flex;
    }
    .icon:lang(de) {
      display: none;
    }
  }
  @container (min-width: 1060px) {
    .bar:not(:lang(de)) {
      gap: 2px;
    }
    .bar:not(:lang(de)) :global(.tb) {
      padding: 5px 9px;
    }
  }
  @container (min-width: 1100px) {
    .icon:lang(de) {
      display: flex;
    }
  }
  @container (min-width: 1210px) {
    .bar {
      gap: 2px;
    }
    .bar:lang(de) :global(.tb) {
      padding: 5px 9px;
    }
  }
</style>
