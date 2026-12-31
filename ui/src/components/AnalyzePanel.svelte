<script lang="ts">
  // Analyze mode's part of the project panel, above the project tree (F-600):
  // all parts together, then each part, with the value of the tool that
  // shows. A click shows that part alone; in Compare it puts the part beside
  // another one. The core works the values out.
  import { getContext } from 'svelte';
  import { toolNow } from '../lib/analyze';
  import { centreText, massText, partRow } from '../lib/analyze-results';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { showPartMenu, type EditMenu } from '../lib/menu/edit-menu.svelte';
  import { partName } from '../lib/names.svelte';
  import { ownParts } from '../lib/references';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import PanelSection from './PanelSection.svelte';

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');
  const menu = getContext<EditMenu>('menu');

  let folded = $state(false);
  /** The parts to weigh: a file to design around weighs nothing (F-704). */
  const parts = $derived(ownParts(core));
  const tool = $derived(toolNow(core, view));
  /** What all parts are together, where the tool has one value for it. */
  const total = $derived.by(() => {
    const { mass_g, centre_of_mass_mm } = core.analysis;
    if (tool === 'mass' && mass_g !== null) return massText(mass_g);
    if (tool === 'centre' && centre_of_mass_mm) return centreText(centre_of_mass_mm);
    // With what is bought, which the masses of the parts leave out (F-406).
    if (tool === 'balance' && core.balance.all) return massText(core.balance.all.mass_g);
    return '';
  });
</script>

{#if core.project}
  <div class="analyze">
    <PanelSection id="analyze-parts" title={t('analyze.parts')} count={parts.length} open={!folded} ontoggle={() => (folded = !folded)}>
      {#if parts.length === 0}
        <p class="empty">{t(core.parts.length === 0 ? 'project.noParts' : 'analyze.noneMade')}</p>
      {:else}
        {#if tool === 'compare'}<p class="hint">{t(view.reviewing ? 'analyze.pickChanged' : 'analyze.pickTwo')}</p>{/if}
        <ul>
          {#if parts.length > 1 && tool !== 'compare'}
            <li class="all">
              <ActionButton id="analyze.all" variant="text">
                <span class="name">{t('analyze.all')}</span>
                <span class="value num">{total}</span>
              </ActionButton>
            </li>
          {/if}
          {#each parts as { id } (id)}
            {@const row = partRow(core, view, id)}
            {@const count = core.analysis.parts.find((p) => p.part === id)?.count ?? 1}
            <li data-analyze-part={id} oncontextmenu={(event) => void showPartMenu(core, menu, event, id)}>
              <ActionButton id={`analyze.part.${id}`} variant="text">
                <span class="name">{partName(id)}{#if count > 1 && (tool === 'mass' || tool === 'balance')}<span class="times">{t('analyze.times', { count })}</span>{/if}</span>
                <span class="value num">{row.value}</span>
                {#if row.note}<span class="note" class:warns={row.warns}>{row.note}</span>{/if}
              </ActionButton>
            </li>
          {/each}
        </ul>
      {/if}
    </PanelSection>
  </div>
{/if}

<style>
  .analyze {
    margin-bottom: 14px;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li > :global(.tb) {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    justify-content: space-between;
    gap: 0 8px;
    width: 100%;
    min-height: 28px;
    padding: 4px 6px 4px 22px;
    text-align: left;
  }
  li > :global(.tb[aria-pressed='true']) {
    background: var(--accent-soft);
  }
  .name {
    min-width: 0;
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  .all .name {
    font-weight: 600;
  }
  .times {
    margin-left: 4px;
    font-weight: 400;
    color: var(--muted);
  }
  .value {
    margin-left: auto;
    font-variant-numeric: tabular-nums;
  }
  .note {
    flex-basis: 100%;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .note.warns {
    color: var(--warn);
  }
  .hint,
  .empty {
    margin: 0;
    padding: 2px 6px 6px 22px;
    font-size: 12px;
    color: var(--muted);
  }
</style>
