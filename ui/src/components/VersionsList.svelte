<script lang="ts">
  // The Versions tab (F-114): the variants the user changes over between, and
  // every kept version, newest first. A version is looked at before the
  // project goes back to it: Compare holds it against the project in the
  // view. The names are the user's or a shared project's, so they show as
  // text (F-810).
  import { getContext } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { moment } from '../lib/history';
  import { t } from '../lib/i18n/index.svelte';
  import { keptAt, variantName, versionName } from '../lib/versions';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import Icon from './Icon.svelte';
  import NamingForm from './NamingForm.svelte';

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  const variants = $derived(core.versions.variants);
  const versions = $derived(core.versions.versions);
  /** Which variant a version is of says something only where there are, or were, several. */
  const several = $derived(variants.length > 0 || versions.some((version) => version.variant !== null));
  /** What the core said of the last change of variant, when it did not just do it. A form shows its own. */
  const answer = $derived.by(() => {
    const { tool, result } = core.answer ?? {};
    if (view.naming !== null || !result) return null;
    return ['open_variant', 'start_variant', 'change_variant'].includes(tool ?? '') && (!result.ok || result.warnings.length > 0) ? result : null;
  });
</script>

{#if core.project === null}
  <p class="empty">{t('versions.noProject')}</p>
{:else}
  <div class="bar">
    {#if variants.length > 0}
      <span class="label" id="variants-label">{t('versions.variants')}</span>
      <div class="variants" role="group" aria-labelledby="variants-label">
        {#each variants as variant (variant.id)}
          {@const key = variant.id ?? ''}
          <span class={['variant', { open: variant.open }]} data-variant={key}>
            <ActionButton id={`variant.open.${key}`} variant="text">{variantName(variant)}</ActionButton>
            {#if variant.id !== null}
              <ActionButton id={`variant.rename.${key}`}><Icon name="edit" size={12} /></ActionButton>
              {#if !variant.open}<ActionButton id={`variant.remove.${key}`}><Icon name="close" size={12} /></ActionButton>{/if}
            {/if}
          </span>
        {/each}
      </div>
    {/if}
    <ActionButton id="variant.start" variant="text" tone="secondary" />
    <ActionButton id="version.keep" variant="text" tone="secondary" />
  </div>
  {#if view.naming}<NamingForm naming={view.naming} />{/if}
  {#if answer}<div class="answer"><EditResultLine result={answer} /></div>{/if}
  {#if versions.length === 0}
    <p class="empty">{t('versions.empty')}</p>
  {:else}
    <table aria-label={t('versions.list')}>
      <thead>
        <tr>
          <th scope="col">{t('versions.when')}</th>
          <th scope="col">{t('versions.version')}</th>
          {#if several}<th scope="col">{t('versions.variant')}</th>{/if}
          <th scope="col"><span class="sr">{t('versions.actions')}</span></th>
        </tr>
      </thead>
      <tbody>
        {#each versions as version (version.id)}
          {@const { id } = version}
          <tr data-version={id} aria-current={core.versions.comparing?.id === id ? 'true' : undefined}>
            <td class="when" title={version.at === null ? undefined : moment(version.at)}>{keptAt(version)}</td>
            <th scope="row" class={{ own: version.name !== null }}>
              {versionName(version)}
              {#if version.name !== null && version.printed.length > 0}<span class="tag">{t('versions.printed', { parts: version.printed.join(', ') })}</span>{/if}
              {#if version.same}<span class="tag now">{t('versions.same')}</span>{/if}
              {#if version.error !== null}<span class="tag bad" title={version.error}>{t('versions.cannotOpen')}</span>{/if}
            </th>
            {#if several}<td class="of">{version.error === null ? variantName({ name: version.variant }) : ''}</td>{/if}
            <td class="do">
              <span>
                <ActionButton id={`version.compare.${id}`} variant="text" />
                <ActionButton id={`version.start.${id}`} variant="text" />
                <ActionButton id={`version.rename.${id}`}><Icon name="edit" size={14} /></ActionButton>
                <ActionButton id={`version.delete.${id}`}><Icon name="remove" size={14} /></ActionButton>
              </span>
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
{/if}

<style>
  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 8px;
    padding: 6px 0;
  }
  .label {
    font-size: 12px;
    color: var(--muted);
  }
  /* A sunken track with the open variant raised out of it, as the tabs are. */
  .variants {
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
    padding: 2px;
    margin-right: 8px;
    background: var(--sunken);
    border-radius: 8px;
  }
  .variant {
    display: flex;
    align-items: center;
    min-width: 0;
    border-radius: 6px;
  }
  .variant :global(.tb) {
    padding: 3px 8px;
    font-weight: 500;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .variant :global(.ib) {
    width: 22px;
    height: 22px;
  }
  .variant.open {
    background: var(--raised);
    box-shadow: var(--elev-1);
  }
  .variant.open :global(.tb) {
    color: var(--text);
  }
  .answer {
    padding: 4px 0;
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th,
  td {
    padding: 2px 14px 2px 4px;
    border-bottom: 1px solid var(--divider);
    text-align: left;
    font-weight: 400;
  }
  thead th {
    font-size: 12px;
    color: var(--muted);
  }
  tr[aria-current] {
    background: var(--accent-soft);
  }
  .when {
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
    color: var(--muted);
  }
  tbody th {
    width: 50%;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  /* What the user named stands out from what the app kept by itself. */
  tbody th.own {
    font-weight: 500;
    color: var(--text);
  }
  /* Room for a name: cells that break anywhere are otherwise as narrow as a letter. */
  .of {
    width: 20%;
    overflow-wrap: anywhere;
  }
  .tag {
    margin-left: 6px;
    font-size: 12px;
    font-weight: 400;
    color: var(--muted);
  }
  .now {
    color: var(--ok);
  }
  .bad {
    color: var(--bad);
  }
  .do {
    padding-right: 0;
  }
  .do > span {
    display: flex;
    justify-content: flex-end;
    align-items: center;
    gap: 2px;
    white-space: nowrap;
  }
  .empty {
    margin: 6px 0 10px;
    color: var(--muted);
  }
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
