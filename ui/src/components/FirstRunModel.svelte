<script lang="ts">
  // The guide's second step (spec section 7, "First run"): connect a cloud
  // model or a local one (F-300, F-313). It offers the same three ways as
  // Settings, AI providers, one at a time and with only what a first
  // connection needs; costs, limits and capabilities stay in the settings.
  // A key goes to the core once and is not kept here (F-306).
  import { getContext, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { Failure, ModelProvider } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { broke } from '../lib/failure';
  import { firstWay, modelGap } from '../lib/first-run';
  import { failureMessage, t, type MessageKey } from '../lib/i18n/index.svelte';
  import { foundAt, planStatus, serverStatus } from '../lib/model-status';
  import { cutOff, MODEL_PROVIDERS, modelLabel, sourceName } from '../lib/project-actions';
  import ActionButton from './ActionButton.svelte';
  import ReportLink from './ReportLink.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');

  const WAYS: Record<ModelProvider, { label: MessageKey; about: MessageKey }> = {
    claude_code: { label: 'firstRun.way.claude_code', about: 'model.plan.about' },
    anthropic: { label: 'firstRun.way.anthropic', about: 'model.api.about' },
    openai_compatible: { label: 'firstRun.way.openai_compatible', about: 'model.local.about' },
  };

  /** The way the user picked, or the one that needs least. */
  let picked = $state<ModelProvider | null>(null);
  const way = $derived(picked ?? firstWay(core));
  let key = $state('');
  let typedAddress = $state<string | null>(null);
  let typedModel = $state<string | null>(null);
  let busy = $state(false);
  /** Why the core refused the last connection, and for which way. */
  let refused = $state<{ way: ModelProvider; failure: Failure } | null>(null);

  const address = $derived(typedAddress ?? core.models.openai_compatible.base_url);
  const offered = $derived(foundAt(core.models, address));
  const localModel = $derived(typedModel ?? (core.models.openai_compatible.model || (offered[0] ?? '')));
  const off = $derived(way !== 'openai_compatible' && cutOff(core.models, way, core.privacy.local_only));
  const keySaved = $derived(core.keys.providers.find((k) => k.provider === 'anthropic')?.saved === true);
  const plan = $derived(planStatus(core.models));
  const server = $derived(serverStatus(core.models, address));
  const gap = $derived(modelGap(core));
  const detected = $derived(core.models.provider ? core.models[core.models.provider].capabilities?.error : null);

  // The step asks Claude Code once whether it is signed in, as the settings do.
  $effect(() => {
    const { found, version, error } = core.models.claude_code;
    if (way === 'claude_code' && found && version === null && error === null && !core.privacy.local_only) {
      untrack(() => void core.checkClaudeCode());
    }
  });

  const canConnect = $derived.by(() => {
    if (busy || off) return false;
    if (way === 'claude_code') return core.models.claude_code.signed_in === true;
    if (way === 'anthropic') return key.trim() !== '' || keySaved;
    return address.trim() !== '' && localModel.trim() !== '';
  });

  async function connect(): Promise<void> {
    busy = true;
    refused = null;
    const to = way;
    const typed = key;
    const keep = () => {
      if (core.failure) refused = { way: to, failure: core.failure };
    };
    try {
      if (to === 'anthropic' && typed.trim() !== '') {
        if (!(await core.saveKey(to, typed))) return keep();
        // A saved key never stays in the window.
        if (key === typed) key = '';
      }
      const local = to === 'openai_compatible';
      const model = local ? localModel : core.models[to].model;
      if (!(await core.setModel(to, model, local ? address : null))) return keep();
      typedAddress = null;
      typedModel = null;
    } finally {
      busy = false;
    }
  }

  // Every button is a registered action (NF-20).
  $effect.pre(() => {
    const removes = [
      ...MODEL_PROVIDERS.map((provider) =>
        actions.register({
          id: `firstRun.way.${provider}`,
          label: () => WAYS[provider].label,
          palette: false,
          pressed: () => way === provider,
          run: () => (picked = provider),
        }),
      ),
      actions.register({
        id: 'firstRun.connect',
        label: () => (way === 'anthropic' && key.trim() !== '' ? 'firstRun.saveAndConnect' : 'firstRun.connect'),
        title: () => 'firstRun.connectTitle',
        palette: false,
        enabled: () => canConnect,
        run: () => void connect(),
      }),
      actions.register({
        id: 'firstRun.discover',
        label: () => 'model.discover',
        title: () => 'model.discoverTitle',
        palette: false,
        enabled: () => address.trim() !== '',
        run: () => void core.discoverModels(address),
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  function onenter(event: KeyboardEvent, action: string): void {
    if (event.key === 'Enter' && !event.isComposing) {
      event.preventDefault();
      actions.run(action);
    }
  }
</script>

<div class="ways" role="group" aria-label={t('firstRun.ways')}>
  {#each MODEL_PROVIDERS as provider (provider)}
    <ActionButton id={`firstRun.way.${provider}`} variant="text" tone="secondary" />
  {/each}
</div>

<div class="card way" role="group" aria-label={t(WAYS[way].label)}>
  <p class="note">{t(WAYS[way].about)}</p>
  {#if off}
    <p class="note" role="status">{t('model.cloudOff')}</p>
  {:else if way === 'claude_code'}
    <div class="row">
      <p class={plan.bad ? 'status bad' : 'status'} role="status">
        {t(plan.key, plan.params)}
        {#if plan.detail}<span class="detail">{plan.detail}</span>{/if}
      </p>
      <ActionButton id="model.check" variant="text" tone="secondary" />
    </div>
  {:else if way === 'anthropic'}
    <div class="row">
      <label for="first-run-key">{t('keys.label')}</label>
      <input
        id="first-run-key"
        type="password"
        autocomplete="off"
        spellcheck="false"
        placeholder={t(keySaved ? 'firstRun.keySaved' : 'keys.placeholder')}
        bind:value={key}
        onkeydown={(event) => onenter(event, 'firstRun.connect')}
      />
    </div>
    <p class="note">{t('firstRun.keyNote')}</p>
    {#if core.keys.error}<p class="bad" role="alert">{failureMessage(core.keys.error.code)}</p>{/if}
  {:else}
    <div class="row">
      <label for="first-run-address">{t('model.baseUrl')}</label>
      <input
        id="first-run-address"
        type="url"
        autocomplete="off"
        spellcheck="false"
        bind:value={() => address, (value) => (typedAddress = value)}
        onkeydown={(event) => onenter(event, 'firstRun.discover')}
      />
      <ActionButton id="firstRun.discover" variant="text" tone="secondary" />
    </div>
    <p class={server.bad ? 'status bad' : 'status'} role="status">
      {t(server.key, server.params)}
      {#if server.detail}<span class="detail">{server.detail}</span>{/if}
    </p>
    <div class="row">
      <label for="first-run-model">{t('model.name')}</label>
      <input
        id="first-run-model"
        type="text"
        list="first-run-models"
        autocomplete="off"
        spellcheck="false"
        placeholder="qwen3:8b"
        bind:value={() => localModel, (value) => (typedModel = value)}
        onkeydown={(event) => onenter(event, 'firstRun.connect')}
      />
      <datalist id="first-run-models">{#each offered as id (id)}<option value={id}></option>{/each}</datalist>
    </div>
    <p class="note">{t('firstRun.localNote')}</p>
  {/if}
  <div class="row end"><ActionButton id="firstRun.connect" variant="text" tone="secondary" /></div>
  {#if refused?.way === way}
    <p class="bad" role="alert">{failureMessage(refused.failure.code)} {refused.failure.detail}</p>
    {#if broke(refused.failure.code)}<ReportLink />{/if}
  {/if}
</div>

<p class="now" role="status" data-gap={gap ?? 'ready'}>
  {#if gap === null && core.chat.model}
    {#if core.models.provider}
      {t('model.inUse', {
        model: modelLabel(core.models, core.chat.model),
        provider: t(sourceName(core.models, core.models.provider)),
      })}
    {:else}
      {t('model.inUseAlone', { model: core.chat.model })}
    {/if}
  {:else}
    {t(`firstRun.gap.${gap ?? 'none'}`)}
    {#if gap === 'refused' && detected}<span class="detail">{failureMessage(detected.code)} {detected.detail}</span>{/if}
  {/if}
</p>

<style>
  .ways,
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 8px;
  }
  .ways :global(.btn[aria-pressed='true']) {
    border-color: var(--accent);
    background: var(--accent-soft);
    color: var(--accent);
  }
  .way {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px 14px;
    margin: 10px 0;
  }
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .note,
  .detail {
    font-size: 12px;
    color: var(--muted);
  }
  .status {
    flex: 1;
    min-width: 200px;
  }
  .detail {
    display: block;
  }
  .bad {
    color: var(--bad);
  }
  label {
    flex: 0 0 110px;
  }
  input {
    flex: 1;
    min-width: 160px;
    padding: 5px 8px;
    font: inherit;
    color: inherit;
    background: var(--panel);
    border: 1px solid var(--input-border);
    border-radius: 6px;
  }
  .end {
    justify-content: flex-end;
  }
  .now[data-gap='ready'] {
    font-weight: 500;
  }
</style>
