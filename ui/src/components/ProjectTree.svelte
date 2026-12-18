<script lang="ts">
  // The project panel: parts with their features, and the parameters with
  // their values (spec section 7). It shows the core's slices as they are;
  // each part's lifecycle status joins once the core derives it (AD-14).
  import { getContext } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import ActionButton from './ActionButton.svelte';

  const core = getContext<CoreState>('core');
</script>

{#if core.project}
  <div class="tree">
    <section aria-labelledby="project-parts">
      <h3 id="project-parts">{t('project.parts')}</h3>
      {#if core.parts.length === 0}
        <p class="empty">{t('project.noParts')}</p>
      {:else}
        <ul class="parts">
          {#each core.parts as part (part.id)}
            <li>
              <span class="part">{part.id}</span>
              {#if part.features.length > 0}
                <ul class="features">
                  {#each part.features as feature (feature.id)}
                    <li><span>{feature.id}</span> <span class="kind">{feature.kind}</span></li>
                  {/each}
                </ul>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
    </section>
    <section aria-labelledby="project-parameters">
      <h3 id="project-parameters">{t('project.parameters')}</h3>
      {#if core.parameters.length === 0}
        <p class="empty">{t('project.noParameters')}</p>
      {:else}
        <table aria-labelledby="project-parameters">
          <thead>
            <tr>
              <th scope="col">{t('project.parameter')}</th>
              <th scope="col">{t('project.expression')}</th>
              <th scope="col">{t('project.value')}</th>
            </tr>
          </thead>
          <tbody>
            {#each core.parameters as parameter (parameter.name)}
              <tr class:error={parameter.error !== null}>
                <th scope="row">{parameter.name}</th>
                <td>{parameter.expression}</td>
                <td class="num" title={parameter.error ?? undefined}>{parameter.value ?? t('project.noValue')}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      {/if}
    </section>
  </div>
{:else}
  <p class="empty">{t('project.empty')}</p>
  <div class="start">
    <ActionButton id="project.new" variant="text" />
    <ActionButton id="project.open" variant="text" />
  </div>
{/if}

<style>
  .tree {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  h3 {
    margin: 0 0 6px;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--muted);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .parts > li {
    padding: 3px 0;
  }
  .part {
    font-weight: 500;
  }
  .features {
    margin: 2px 0 0 6px;
    padding-left: 10px;
    border-left: 1px solid var(--divider);
  }
  .features li {
    padding: 2px 0;
  }
  .kind {
    color: var(--muted);
    font-size: 12px;
  }
  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 12px;
  }
  th,
  td {
    text-align: left;
    padding: 3px 6px 3px 0;
    vertical-align: top;
    overflow-wrap: anywhere;
  }
  thead th {
    color: var(--muted);
    font-weight: 500;
  }
  tbody th {
    font-weight: 500;
  }
  .num {
    font-variant-numeric: tabular-nums;
  }
  tr.error td.num {
    color: var(--bad);
  }
  .empty {
    color: var(--muted);
    margin: 0 0 10px;
  }
  .start {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
  }
</style>
