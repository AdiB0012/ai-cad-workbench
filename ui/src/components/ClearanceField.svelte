<script lang="ts">
  // How much air the user wants between any two placed parts (F-112): empty
  // for none, and then only parts that overlap are findings. Enter or
  // leaving the field sends `set_clearance`, one undo step. No model may
  // call that tool: one that lowers it would pass its own work (AD-18).
  import { getContext } from 'svelte';
  import { CLEARANCE_MM } from '../lib/collisions';
  import type { CoreState } from '../lib/core-state.svelte';
  import { locale, t } from '../lib/i18n/index.svelte';

  const core = getContext<CoreState>('core');

  const now = $derived(core.collisions.clearance_mm);
  const held = $derived(now === null ? '' : new Intl.NumberFormat(locale(), { maximumFractionDigits: 3, useGrouping: false }).format(now));
  /** What the user typed and has not sent, or `null`. */
  let typed = $state<string | null>(null);
  const text = $derived(typed ?? held);

  /** The number in the field, `null` for none, or `NaN` for what is no clearance. */
  const value = $derived.by(() => {
    const written = text.trim().replace(',', '.');
    if (written === '') return null;
    const number = Number(written);
    const [above, most] = CLEARANCE_MM;
    return number > above && number <= most ? number : Number.NaN;
  });
  const wrong = $derived(Number.isNaN(value));

  /** What the core was asked for and has not answered: Enter also ends the typing, and must not ask twice. */
  let asked = $state<{ value: number | null } | null>(null);

  async function send(): Promise<void> {
    if (typed === null || wrong || (asked && asked.value === value)) return;
    if (value === now) {
      typed = null;
      return;
    }
    const sent = typed;
    const label = value === null ? t('edit.noClearance') : t('edit.setClearance', { clearance: sent.trim() });
    asked = { value };
    const result = await core.edit('set_clearance', value === null ? {} : { clearance_mm: value }, label);
    asked = null;
    // What the core refused stays to be mended, and so does what was typed since.
    if (result?.ok && typed === sent) typed = null;
  }

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter') void send();
    else if (event.key === 'Escape' && typed !== null) {
      typed = null;
      event.stopPropagation();
    }
  }
</script>

<label title={t('clash.clearanceTitle')}>
  <span>{t('clash.clearance')}</span>
  <input
    type="text"
    inputmode="decimal"
    autocomplete="off"
    spellcheck="false"
    value={text}
    placeholder={t('clash.clearanceNone')}
    aria-invalid={wrong}
    aria-describedby={wrong ? 'clearance-wrong' : undefined}
    oninput={(event) => (typed = event.currentTarget.value)}
    onchange={() => void send()}
    {onkeydown}
  />
  <span>mm</span>
</label>
{#if wrong}<span class="wrong" id="clearance-wrong" role="alert">{t('clash.clearanceWrong', { most: CLEARANCE_MM[1] })}</span>{/if}

<style>
  label {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--muted);
  }
  input {
    width: 58px;
    padding: 3px 6px;
    font: inherit;
    color: var(--text);
    text-align: right;
    background: var(--panel);
    border: 1px solid var(--input-border);
    border-radius: 6px;
  }
  input[aria-invalid='true'] {
    border-color: var(--bad);
  }
  .wrong {
    order: 1;
    flex-basis: 100%;
    padding-left: 20px;
    font-size: 12px;
    color: var(--bad);
  }
</style>
