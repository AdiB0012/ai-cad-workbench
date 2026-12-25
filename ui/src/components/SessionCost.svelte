<script lang="ts">
  // F-305: what the conversation has cost, in the assistant panel's head,
  // as the mockups show it. A click opens the details under it: the
  // request, the session, the project and the provider's month, with what
  // the request and the month may cost.
  import { getContext, tick } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { CostTotal } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { costOf, costsInUse, count, monthName, usd, usedOf } from '../lib/costs';
  import { t } from '../lib/i18n/index.svelte';
  import { sourceName } from '../lib/project-actions';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const session = $derived(core.chat.session);
  const own = $derived(costsInUse(core));

  /** The label: a session with replies of unknown price says so. */
  const label = $derived.by(() => {
    if (session.unpriced_tokens === 0) return t('cost.session', { cost: usd(session.cost_usd) });
    if (session.cost_usd === 0) return t('cost.sessionUnknown');
    return t('cost.sessionPart', { cost: usd(session.cost_usd) });
  });

  interface Row {
    id: string;
    label: string;
    cost: string;
    tokens: number;
  }
  const rows = $derived.by((): Row[] => {
    const { spent, limits } = core.chat;
    const total = (id: string, label: string, of: CostTotal): Row => ({ id, label, cost: costOf(of), tokens: of.tokens });
    const out: Row[] = [
      {
        id: 'request',
        label: t('cost.request'),
        cost:
          spent.cost_usd !== null
            ? t('cost.of', { used: usedOf(spent.cost_usd, limits.cost_usd), allowed: usd(limits.cost_usd) })
            : t(spent.tokens === 0 ? 'cost.none' : 'cost.unknown'),
        tokens: spent.tokens,
      },
      total('session', t('cost.thisSession'), session),
      total('project', t('cost.project'), core.costs.project),
    ];
    if (own) {
      const label = t('cost.provider', {
        provider: t(sourceName(core.models, own.provider)),
        month: monthName(core.costs.month),
      });
      const month = total('month', label, own.month);
      if (own.budget) month.cost = t('cost.of', { used: usedOf(own.budget.used_usd, own.budget.allowed_usd), allowed: usd(own.budget.allowed_usd) });
      out.push(month);
    }
    return out;
  });
  /** Tokens the project's cost leaves out: their models have no known price. */
  const unpriced = $derived(Math.max(session.unpriced_tokens, core.costs.project.unpriced_tokens));

  let open = $state(false);
  let button = $state<HTMLButtonElement>();
  let details = $state<HTMLElement>();
  let place = $state({ top: 0, right: 0 });

  /** Puts the details right under the button, against its right edge and inside the window. */
  function placeDetails(): void {
    if (!button) return;
    const at = button.getBoundingClientRect();
    const width = details?.offsetWidth ?? 0;
    const right = window.innerWidth - at.right;
    place = { top: at.bottom + 6, right: Math.max(4, Math.min(right, window.innerWidth - width - 4)) };
  }

  function toggle(): void {
    if (open) {
      close();
      return;
    }
    placeDetails();
    open = true;
    void tick().then(() => {
      placeDetails();
      details?.focus();
    });
  }

  function close(): void {
    open = false;
    button?.focus();
  }

  $effect.pre(() =>
    actions.register({
      id: 'cost.menu',
      label: () => 'cost.menu',
      title: () => 'cost.menuTitle',
      run: () => {
        // From the palette, after it has closed and given its focus back.
        void tick().then(toggle);
      },
    }),
  );

  // A click or a focus outside the details closes them.
  function onoutside(event: Event): void {
    if (!open) return;
    const target = event.target as Node | null;
    if (target && (details?.contains(target) || button?.contains(target))) return;
    open = false;
  }

  function onkeydown(event: KeyboardEvent): void {
    if (!open || event.key !== 'Escape') return;
    event.preventDefault();
    event.stopPropagation();
    close();
  }
</script>

<svelte:document onpointerdown={onoutside} onfocusin={onoutside} {onkeydown} />
<svelte:window onresize={() => open && placeDetails()} />

<button
  bind:this={button}
  type="button"
  class="cost"
  data-testid="session-cost"
  data-action="cost.menu"
  aria-haspopup="dialog"
  aria-expanded={open}
  title={t('cost.menuTitle')}
  onclick={() => actions.run('cost.menu')}
>
  <span class="amount">{label}</span>
  <Icon name="chevronDown" size={12} />
</button>
{#if open}
  <div
    bind:this={details}
    class="details"
    role="dialog"
    aria-label={t('cost.menu')}
    tabindex="-1"
    style:top={`${place.top}px`}
    style:right={`${place.right}px`}
  >
    <dl>
      {#each rows as row (row.id)}
        <div class="row" data-cost={row.id}>
          <dt>{row.label}</dt>
          <dd>
            <span class="value">{row.cost}</span>
            <span class="tokens">{t('cost.tokens', { count: count(row.tokens) })}</span>
          </dd>
        </div>
      {/each}
    </dl>
    {#if unpriced > 0}<p class="warn">{t('cost.unpriced', { count: count(unpriced) })}</p>{/if}
    {#if core.costs.error}<p class="warn">{t('costs.library')}</p>{/if}
    <p>{t('cost.note')}</p>
    <div class="foot"><ActionButton id="settings.section.providers" variant="text" tone="secondary" /></div>
  </div>
{/if}

<style>
  .cost {
    margin-left: auto;
    min-width: 0;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 26px;
    padding: 0 6px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    color: var(--muted);
    font: inherit;
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    cursor: pointer;
  }
  .cost:hover,
  .cost[aria-expanded='true'] {
    background: var(--hover);
    border-color: var(--border);
    color: var(--text);
  }
  .cost:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }
  .amount {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* A small card right under the button, over the panel. */
  .details {
    position: fixed;
    z-index: 20;
    box-sizing: border-box;
    width: min(320px, calc(100vw - 8px));
    padding: 8px 12px 10px;
    border: 1px solid var(--card-line);
    border-radius: 10px;
    background: var(--card);
    box-shadow:
      var(--elev-2),
      0 10px 30px var(--shadow);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .details:focus {
    outline: none;
  }
  dl {
    margin: 0;
  }
  .row {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 12px;
    padding: 5px 0;
    border-bottom: 1px solid var(--divider);
    font-size: 13px;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    font-variant-numeric: tabular-nums;
  }
  .value {
    font-weight: 500;
  }
  .tokens,
  p {
    font-size: 11px;
    color: var(--muted);
  }
  p {
    margin: 0;
  }
  .warn {
    color: var(--warn);
  }
  .foot {
    display: flex;
    justify-content: flex-end;
  }
</style>
