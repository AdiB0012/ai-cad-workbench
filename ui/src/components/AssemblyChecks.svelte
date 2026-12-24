<script lang="ts">
  // The assembly's own rows above the checks of its parts, in Assemble mode
  // (spec section 7, "Modes"): whether every part stands where the layout
  // puts it, and what the app cannot check yet, so that a green row is never
  // taken for more than it says.
  import { getContext } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { placesCheck } from '../lib/inspector';
  import ActionButton from './ActionButton.svelte';

  const core = getContext<CoreState>('core');
  const check = $derived(placesCheck(core));
</script>

<div class="head"><span class="name">{t('assembly.title')}</span></div>
<ul>
  <li data-check="places" data-status={check.status}>
    <span class={['badge', check.status]} aria-hidden="true"></span>
    <span class="label">{t('assembly.places')}</span>
    <span class="detail">{check.detail}</span>
    {#if check.action}<ActionButton id={check.action} variant="text">{t(check.status === 'fail' ? 'assembly.change' : 'assembly.place')}</ActionButton>{/if}
    <span class="status">{t(check.status === 'none' ? 'checks.status.notChecked' : `checks.status.${check.status}`)}</span>
  </li>
  <li data-check="later" data-status="not_checked">
    <span class="badge none" aria-hidden="true"></span>
    <span class="label">{t('assembly.later')}</span>
    <span class="detail">{t('assembly.laterDetail')}</span>
    <span class="status">{t('checks.status.notChecked')}</span>
  </li>
</ul>

<style>
  /* The rows are drawn as those of the parts are (see IssuesList). */
  .head {
    display: flex;
    align-items: center;
    min-height: 30px;
    padding: 2px 8px 0;
  }
  .name {
    font-weight: 600;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0 0 4px;
  }
</style>
