<script lang="ts">
  // F-302: what a settings card's model can do, value by value: tool
  // calling, image input, structured output, streaming, thinking, the
  // context size and the reply limit. Each value says where it comes from:
  // the adapter, the user, detection, or what the app assumes. The user can
  // set each one by hand, except what the adapter decides itself, or go
  // back to detection with Auto. The card detects its model once when it
  // opens; Detect again asks anew.
  import { getContext, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { CapabilityView, Failure, ModelProvider } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { failureMessage, locale, t } from '../lib/i18n/index.svelte';
  import ActionButton from './ActionButton.svelte';

  let { provider }: { provider: ModelProvider } = $props();

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const view = $derived(core.models[provider].capabilities);
  let detecting = $state(false);
  /** Why the core refused the last value the user set, until one is kept. */
  let refused = $state<Failure | null>(null);

  async function detect(again: boolean): Promise<void> {
    detecting = true;
    try {
      await core.detectCapabilities(provider, again);
    } finally {
      detecting = false;
    }
  }

  // A model that detection has not answered for is asked once, when the
  // card shows it. A failure stays until the user asks again.
  $effect(() => {
    const shown = view;
    if (!shown || shown.detected || shown.error) return;
    untrack(() => {
      if (!detecting) void detect(false);
    });
  });

  $effect.pre(() =>
    actions.register({
      id: `model.detect.${provider}`,
      label: () => 'model.detect',
      title: () => 'model.detectTitle',
      params: () => ({ model: view?.model ?? '' }),
      palette: false,
      enabled: () => view !== null && !detecting,
      run: () => void detect(true),
    }),
  );

  const TOKENS = new Set(['context_tokens', 'output_tokens']);

  function shown(value: boolean | number | null): string {
    if (value === null) return t('capability.unknown');
    if (typeof value === 'boolean') return t(value ? 'capability.yes' : 'capability.no');
    return t('capability.tokens', { count: value.toLocaleString(locale()) });
  }

  /** What Auto gives: the value without the user's, where the window knows it. */
  function auto(cap: CapabilityView): string {
    const value = cap.origin === 'set' ? cap.detected : cap.value;
    if (value === null && cap.origin === 'set') return t('capability.autoUnknown');
    return t('capability.auto', { value: shown(value) });
  }

  function choice(cap: CapabilityView): string {
    if (cap.origin !== 'set') return 'auto';
    return cap.value === true ? 'yes' : 'no';
  }

  async function set(cap: CapabilityView, value: boolean | number | null): Promise<void> {
    const ok = await core.setCapability(provider, cap.name, value);
    refused = ok ? null : core.failure;
  }

  function setFlag(cap: CapabilityView, picked: string): void {
    void set(cap, picked === 'auto' ? null : picked === 'yes');
  }

  function setTokens(cap: CapabilityView, field: HTMLInputElement): void {
    const text = field.value.trim();
    // A text the field cannot read as a number shows as empty, which
    // would mean Auto: it is refused instead. The core checks the rest.
    if (field.validity.badInput) void set(cap, Number.NaN);
    else void set(cap, text === '' ? null : Number(text));
  }

  function sourceLine(): string {
    if (!view) return '';
    if (detecting) return t('capability.detecting');
    if (view.detected && view.source) return t('capability.source', { source: t(`capability.source.${view.source}`) });
    if (view.detected) return t('capability.nothingFound');
    if (view.error) return t('capability.failed');
    return t('capability.notDetected');
  }
</script>

{#if view}
  <div class="caps" role="group" aria-labelledby={`caps-${provider}`}>
    <div class="head">
      <span id={`caps-${provider}`} class="title">{t('capability.title', { model: view.model })}</span>
      <span class="source" aria-live="polite">{sourceLine()}</span>
      <ActionButton id={`model.detect.${provider}`} variant="text" />
    </div>
    {#if view.error && !detecting}
      <p class="bad" role="alert">{failureMessage(view.error.code)} <span class="detail">{view.error.detail}</span></p>
    {/if}
    <table>
      <tbody>
        {#each view.values as cap (cap.name)}
          {@const field = `cap-${provider}-${cap.name}`}
          <tr data-capability={cap.name} data-origin={cap.origin}>
            <th scope="row"><label for={field}>{t(`capability.${cap.name}`)}</label></th>
            <td class="value">
              {#if cap.origin === 'fixed'}
                <output id={field}>{shown(cap.value)}</output>
              {:else if TOKENS.has(cap.name)}
                <input
                  id={field}
                  type="number"
                  min="1"
                  step="1"
                  inputmode="numeric"
                  placeholder={auto(cap)}
                  value={cap.origin === 'set' ? cap.value : ''}
                  onchange={(event) => setTokens(cap, event.currentTarget)}
                />
              {:else}
                <select id={field} value={choice(cap)} onchange={(event) => setFlag(cap, event.currentTarget.value)}>
                  <option value="auto">{auto(cap)}</option>
                  <option value="yes">{t('capability.yes')}</option>
                  <option value="no">{t('capability.no')}</option>
                </select>
              {/if}
            </td>
            <td class="origin">{t(`capability.origin.${cap.origin}`)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
    {#if refused}
      <p class="bad" role="alert">{t('capability.refused')} <span class="detail">{refused.detail}</span></p>
    {/if}
  </div>
{/if}

<style>
  .caps {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-top: 6px;
    border-top: 1px solid var(--divider);
  }
  .head {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .title {
    color: var(--muted);
  }
  .source {
    flex: 1;
    font-size: 12px;
    color: var(--muted);
  }
  table {
    border-collapse: collapse;
    font-size: 12px;
  }
  th,
  td {
    text-align: left;
    padding: 2px 10px 2px 0;
    font-weight: normal;
  }
  th {
    width: 110px;
    color: var(--muted);
  }
  .value select,
  .value input {
    width: 160px;
    box-sizing: border-box;
    font: inherit;
    font-size: 12px;
    color: var(--text);
    padding: 2px 6px;
    background: var(--card);
    border: 1px solid var(--input-border);
    border-radius: 6px;
  }
  .origin {
    color: var(--muted);
  }
  tr[data-origin='set'] .origin {
    color: var(--accent);
  }
  .bad {
    margin: 0;
    font-size: 12px;
    color: var(--bad);
  }
  .detail {
    color: var(--muted);
    overflow-wrap: anywhere;
  }
</style>
