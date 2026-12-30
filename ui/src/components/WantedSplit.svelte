<script lang="ts">
  // The share of the weight the front axle is wanted to carry (F-406): a
  // parameter of the project, so the assistant and the Checks tab read the
  // same number. Empty for none. A parameter that follows others keeps its
  // expression until the user types a number here.
  import { getContext } from 'svelte';
  import { tenths, WANTED } from '../lib/balance';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { lockedBy } from '../lib/menu/design-bar';
  import PriceField from './PriceField.svelte';

  const core = getContext<CoreState>('core');
  const now = $derived(core.balance.wanted_pct);

  /** A share from 1 to 99, `null` for none, or `NaN`. */
  function read(text: string): number | null {
    const written = text.trim().replace('%', '').trim().replace(',', '.');
    if (written === '') return null;
    const share = Number(written);
    return share >= 1 && share <= 99 ? share : Number.NaN;
  }

  async function send(share: number | null): Promise<boolean> {
    if (lockedBy(core) !== null) return false;
    if (share === now) return true;
    const result =
      share === null
        ? await core.edit('delete_parameter', { name: WANTED }, t('balance.noWantedEdit'))
        : await core.edit('set_parameter', { name: WANTED, value: String(share) }, t('balance.wantedEdit', { share: tenths(share) }));
    return result?.ok === true;
  }
</script>

<div class="wanted">
  <span>{t('balance.wanted')}</span>
  <span class="field">
    <PriceField label={t('balance.wanted')} title={t('balance.wantedTitle')} held={now === null ? '' : tenths(now)} hint={t('balance.wantedNone')} wrong="balance.wantedWrong" {read} {send} />
  </span>
  <span>%</span>
</div>

<style>
  .wanted {
    display: flex;
    align-items: baseline;
    gap: 6px;
    padding: 4px 0;
    color: var(--muted);
  }
  .wanted > :first-child {
    margin-right: auto;
  }
  .field {
    flex: 0 1 72px;
    min-width: 0;
  }
</style>
