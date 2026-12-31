<script lang="ts">
  // Settings (spec section 7): those of the open project
  // (ProjectSettings), then the app's: general, with the theme and the
  // language; AI providers; printers and calibration; materials; other
  // programs that may work in the app (ProgramsSection, F-310);
  // privacy with the local-only switch and the connection log. Each section
  // fills in with its own feature; until then it says what is missing.
  // F-300, F-313: the AI providers section sets up each way to reach a
  // model, one card each: Claude on the user's plan through Claude Code,
  // Claude with an API key, and a local model or another server. Each card
  // can also pick its model, as the chat's model menu does; the
  // conversation goes on with it (UC-08). F-306: a card saves its
  // provider's API key in the OS keychain. A key goes to the core once and
  // is not kept here; the window only learns whether the keychain holds
  // one. F-302: each card shows what its model can do, and the user can
  // set each value by hand. F-305: each card shows what its replies cost,
  // with the monthly budget and the model's price (CostsSection). F-312:
  // below them, a model can be tested with design tasks (ModelTest). F-502:
  // the materials section edits and adds materials (MaterialsSettings).
  // F-500: the printers section lists the printers and imports them from a
  // slicer (PrintersSection), above their fit tables (CalibrationSection).
  import { getContext, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { Failure, Limits, ModelProvider } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { foundAt, planStatus, serverStatus, type StatusLine } from '../lib/model-status';
  import { cutOff, KEY_PROVIDERS, MODEL_PROVIDERS, modelLabel, providerName, sourceName } from '../lib/project-actions';
  import { failureMessage, locale, LOCALES, t, type MessageKey } from '../lib/i18n/index.svelte';
  import { SETTINGS_SECTIONS, THEMES, type View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import CalibrationSection from './CalibrationSection.svelte';
  import CapabilitiesTable from './CapabilitiesTable.svelte';
  import CostsSection from './CostsSection.svelte';
  import MaterialsSettings from './MaterialsSettings.svelte';
  import Icon from './Icon.svelte';
  import ModelTest from './ModelTest.svelte';
  import Modal from './Modal.svelte';
  import PrintersSection from './PrintersSection.svelte';
  import ProgramsSection from './ProgramsSection.svelte';
  import ProjectSettings from './ProjectSettings.svelte';
  import SlicerSection from './SlicerSection.svelte';
  import SplitSection from './SplitSection.svelte';

  const view = getContext<View>('view');
  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const section = $derived(view.settingsSection);

  /** The section's own page. Another section starts at its top, unless something in it asks to be seen. */
  let page = $state<HTMLElement>();
  $effect.pre(() => {
    void section;
    untrack(() => page?.scrollTo({ top: 0 }));
  });

  /** What the user typed into each provider's key field, until it is saved. */
  let typed = $state<Record<string, string>>({});
  let saving = $state<string | null>(null);

  async function save(provider: string): Promise<void> {
    const key = typed[provider] ?? '';
    saving = provider;
    try {
      // Once the keychain has it, the field empties: a saved key never
      // stays in the window. A key that was not saved stays to try again.
      if ((await core.saveKey(provider, key)) && typed[provider] === key) {
        typed[provider] = '';
      }
    } finally {
      saving = null;
    }
  }

  // Each provider's key has its own Save action (NF-20). It needs the
  // field, so it lives here; Remove is registered with the app's actions.
  $effect.pre(() => {
    const removes = KEY_PROVIDERS.map((provider) =>
      actions.register({
        id: `keys.save.${provider}`,
        label: () => 'keys.save',
        title: () => 'keys.saveTitle',
        params: () => ({ provider: t(providerName(provider)) }),
        palette: false,
        enabled: () => saving === null && (typed[provider] ?? '').trim() !== '',
        run: () => void save(provider),
      }),
    );
    return () => removes.forEach((remove) => remove());
  });

  /** An example of each adapter's model names, as the field's placeholder. */
  const MODEL_EXAMPLES: Record<ModelProvider, string> = {
    claude_code: 'claude-sonnet-5-5',
    anthropic: 'claude-sonnet-5-5',
    openai_compatible: 'qwen3:8b',
  };
  const CARD_TITLES: Record<ModelProvider, MessageKey> = {
    claude_code: 'model.plan.title',
    anthropic: 'model.api.title',
    openai_compatible: 'model.local.title',
  };
  const CARD_ABOUT: Record<ModelProvider, MessageKey> = {
    claude_code: 'model.plan.about',
    anthropic: 'model.api.about',
    openai_compatible: 'model.local.about',
  };

  /** What the user typed for each adapter's model and the server's address, until it is used. */
  let typedModel = $state<Partial<Record<ModelProvider, string>>>({});
  let typedBaseUrl = $state<string | null>(null);
  const modelName = (provider: ModelProvider) => typedModel[provider] ?? core.models[provider].model;
  const baseUrl = $derived(typedBaseUrl ?? core.models.openai_compatible.base_url);
  let using = $state(false);
  /** Why the core refused the last pick, and for which adapter, until the next one works. */
  let refused = $state<{ provider: ModelProvider; failure: Failure } | null>(null);
  /** Why the settings file did not keep the last pick, which the core uses all the same. */
  let notKept = $state<Failure | null>(null);

  /** The models the field offers: the Claude models, or what the server at the typed address offered. */
  function offered(provider: ModelProvider): { id: string; label: string }[] {
    if (provider !== 'openai_compatible') return core.models.claude_models;
    return foundAt(core.models, baseUrl).map((id) => ({ id, label: id }));
  }

  /** The Claude models whose requests Anthropic keeps for 30 days, by name. */
  const retained = $derived(
    new Intl.ListFormat(locale(), { type: 'conjunction' }).format(
      core.models.claude_models.filter((m) => m.retained).map((m) => m.label),
    ),
  );

  async function useModel(provider: ModelProvider): Promise<void> {
    using = true;
    try {
      const ok = await core.setModel(provider, modelName(provider), provider === 'openai_compatible' ? baseUrl : null);
      // `io` says only that the settings file did not keep the pick: the
      // core uses it until the app closes.
      const failure = ok ? null : core.failure;
      if (ok || failure?.code === 'io') {
        // The fields show what the core holds.
        typedModel[provider] = undefined;
        if (provider === 'openai_compatible') typedBaseUrl = null;
        refused = null;
        notKept = failure;
        if (provider === 'claude_code' && core.models.claude_code.version === null && !core.privacy.local_only) {
          void core.checkClaudeCode();
        }
      } else if (failure) {
        refused = { provider, failure };
        notKept = null;
      }
    } finally {
      using = false;
    }
  }

  // The model's actions need the form, so they live here (NF-20).
  $effect.pre(() => {
    const removes = MODEL_PROVIDERS.map((provider) =>
      actions.register({
        id: `model.use.${provider}`,
        label: () => 'model.use',
        title: () => 'model.useTitle',
        params: () => ({ provider: t(CARD_TITLES[provider]) }),
        palette: false,
        enabled: () =>
          !using && modelName(provider).trim() !== '' && (provider !== 'openai_compatible' || baseUrl.trim() !== ''),
        run: () => void useModel(provider),
      }),
    );
    removes.push(
      actions.register({
        id: 'settings.model.discover',
        label: () => 'model.discover',
        title: () => 'model.discoverTitle',
        palette: false,
        enabled: () => baseUrl.trim() !== '',
        run: () => void core.discoverModels(baseUrl),
      }),
    );
    return () => removes.forEach((remove) => remove());
  });

  // Opening the section asks Claude Code once whether it is signed in.
  $effect(() => {
    if (section !== 'providers' || core.privacy.local_only) return;
    const plan = core.models.claude_code;
    if (plan.found && plan.version === null && plan.error === null) void core.checkClaudeCode();
  });

  function onModelKeydown(event: KeyboardEvent, provider: ModelProvider): void {
    if (event.key === 'Enter' && !event.isComposing) {
      event.preventDefault();
      actions.run(`model.use.${provider}`);
    }
  }

  function onAddressKeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.isComposing) {
      event.preventDefault();
      actions.run('settings.model.discover');
    }
  }

  /** The limits of an AI turn, in the order the card shows them (F-209). */
  const LIMIT_FIELDS: { name: keyof Limits; label: MessageKey }[] = [
    { name: 'tool_calls', label: 'limits.toolCalls' },
    { name: 'minutes', label: 'limits.minutes' },
    { name: 'tokens', label: 'limits.tokens' },
    { name: 'cost_usd', label: 'limits.cost' },
  ];
  /** What the user typed into each limit's field, until it is saved. */
  let typedLimits = $state<Partial<Record<keyof Limits, string>>>({});
  const limitText = (name: keyof Limits) => typedLimits[name] ?? String(core.chat.limits[name]);
  let savingLimits = $state(false);
  /** Why the core refused the last limits, or why the settings file did not keep them. */
  let limitsFailure = $state<Failure | null>(null);

  /** The number typed for `name`, or `null` while the field holds none. */
  function typedNumber(name: keyof Limits): number | null {
    const text = limitText(name).trim().replace(',', '.');
    const value = Number(text);
    return text === '' || !Number.isFinite(value) ? null : value;
  }

  /** The largest whole number the core reads for a count. */
  const WHOLE_MAX = 4_294_967_295;

  /** Whether `name` holds a number the core cannot read: tool calls, minutes and tokens are whole numbers. */
  function notWhole(name: keyof Limits): boolean {
    const value = typedNumber(name);
    return name !== 'cost_usd' && value !== null && !(Number.isInteger(value) && value >= 0 && value <= WHOLE_MAX);
  }

  /** The typed limits, or `null` while a field holds no number the core can read. The core checks the ranges. */
  function typedNumbers(): Limits | null {
    const out = { ...core.chat.limits };
    for (const field of LIMIT_FIELDS) {
      const value = typedNumber(field.name);
      if (value === null || notWhole(field.name)) return null;
      out[field.name] = value;
    }
    return out;
  }

  const limitsChanged = $derived.by(() => {
    const next = typedNumbers();
    return next !== null && LIMIT_FIELDS.some((f) => next[f.name] !== core.chat.limits[f.name]);
  });

  async function saveLimits(): Promise<void> {
    const next = typedNumbers();
    if (!next) return;
    const sent = { ...typedLimits };
    savingLimits = true;
    try {
      const ok = await core.setLimits(next);
      const failure = ok ? null : core.failure;
      // `io`: the settings file did not keep them; the core uses them all
      // the same. The fields then show what the core holds, except one the
      // user changed while the limits were sent.
      if (ok || failure?.code === 'io') {
        for (const field of LIMIT_FIELDS) {
          if (typedLimits[field.name] === sent[field.name]) typedLimits[field.name] = undefined;
        }
      }
      limitsFailure = failure;
    } finally {
      savingLimits = false;
    }
  }

  $effect.pre(() =>
    actions.register({
      id: 'settings.limits.save',
      label: () => 'limits.save',
      title: () => 'limits.saveTitle',
      palette: false,
      enabled: () => !savingLimits && limitsChanged,
      run: () => void saveLimits(),
    }),
  );

  function onLimitKeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.isComposing) {
      event.preventDefault();
      actions.run('settings.limits.save');
    }
  }

  /** The line under a card's title: whether the provider can be used now. */
  function cardStatus(provider: ModelProvider): StatusLine | null {
    if (cutOff(core.models, provider, core.privacy.local_only)) {
      return provider === 'openai_compatible' ? null : { key: 'model.cloudOff' };
    }
    if (provider === 'claude_code') return planStatus(core.models);
    if (provider === 'openai_compatible') return serverStatus(core.models, baseUrl);
    return null;
  }

  /** The key a provider takes, if it takes one. */
  function keyOf(provider: ModelProvider) {
    return core.keys.providers.find((k) => k.provider === provider) ?? null;
  }

  function status(saved: boolean | null): MessageKey {
    if (saved === null) return 'keys.unknown';
    return saved ? 'keys.saved' : 'keys.none';
  }

  function onkeydown(event: KeyboardEvent, provider: string): void {
    if (event.key === 'Enter' && !event.isComposing) {
      event.preventDefault();
      actions.run(`keys.save.${provider}`);
    }
  }
</script>

<Modal labelledby="settings-title" onclose={() => view.closeDialog()} class="settings">
  <div class="frame">
    <header>
      <h2 id="settings-title">{t('settings.open')}</h2>
      <ActionButton id="settings.close"><Icon name="close" /></ActionButton>
    </header>
    <div class="body">
      <div class="side">
        <nav aria-label={t('settings.sections')}>
          <span class="group">{t('settings.group.project')}</span>
          <ActionButton id="settings.section.project" variant="text" />
          <span class="group">{t('settings.group.app')}</span>
          {#each SETTINGS_SECTIONS.filter((item) => item !== 'project') as item (item)}
            <ActionButton id={`settings.section.${item}`} variant="text" />
          {/each}
        </nav>
        <!-- F-121: below the sections, so it is there for an error in any of them. -->
        <div class="report"><ActionButton id="problem.open" variant="text" /></div>
      </div>
      <section aria-labelledby="settings-section-title" bind:this={page}>
        <h3 id="settings-section-title">{t(`settings.${section}`)}</h3>
        {#if section === 'project'}
          <ProjectSettings />
        {:else if section === 'general'}
          <div class="choice" role="group" aria-labelledby="settings-theme">
            <span id="settings-theme">{t('settings.general.theme')}</span>
            <div class="options">
              {#each THEMES as theme (theme)}
                <ActionButton id={`theme.${theme}`} variant="text" />
              {/each}
            </div>
          </div>
          <div class="choice" role="group" aria-labelledby="settings-language">
            <span id="settings-language">{t('settings.general.language')}</span>
            <div class="options">
              {#each LOCALES as lang (lang)}
                <ActionButton id={`language.${lang}`} variant="text" />
              {/each}
            </div>
          </div>
          <!-- The first-run guide opens again from here (spec section 7, "First run"). -->
          <div class="choice" role="group" aria-labelledby="settings-guide">
            <span id="settings-guide">{t('settings.general.guide')}</span>
            <div class="options"><ActionButton id="firstRun.open" variant="text" tone="secondary" /></div>
          </div>
        {:else if section === 'providers'}
          <p class="note">{t('model.where')}</p>
          <p class="in-use" data-testid="model-in-use" aria-live="polite">
            {#if core.models.provider && core.chat.model}
              {t('model.inUse', {
                model: modelLabel(core.models, core.chat.model),
                provider: t(sourceName(core.models, core.models.provider)),
              })}
            {:else if core.chat.model}
              {t('model.inUseAlone', { model: core.chat.model })}
            {:else if core.models.provider}
              {t('model.notConnected', { provider: t(sourceName(core.models, core.models.provider)) })}
            {:else}
              {t('model.none')}
            {/if}
          </p>
          {#if core.models.error}
            <p class="bad" role="alert">{failureMessage(core.models.error.code)} {core.models.error.detail}</p>
          {/if}
          {#if notKept}
            <p class="bad" role="alert">{t('model.notKept')} {notKept.detail}</p>
          {/if}
          {#if core.keys.error}
            <p class="bad" role="alert">{failureMessage(core.keys.error.code)} {t('keys.notSaved')}</p>
          {/if}
          {#each MODEL_PROVIDERS as provider (provider)}
            {@const line = cardStatus(provider)}
            {@const key = keyOf(provider)}
            <div class="card" role="group" aria-labelledby={`settings-model-${provider}`}>
              <div class="card-head">
                <h4 id={`settings-model-${provider}`}>{t(CARD_TITLES[provider])}</h4>
                {#if core.models.provider === provider}<span class="badge">{t('model.inUseBadge')}</span>{/if}
                <span class="test"><ActionButton id={`benchmark.this.${provider}`} variant="text" tone="secondary" /></span>
              </div>
              <p class="note">{t(CARD_ABOUT[provider])}</p>
              {#if provider !== 'openai_compatible' && retained}
                <p class="note">{t('model.retained', { models: retained })}</p>
              {/if}
              {#if provider === 'openai_compatible'}
                <div class="field">
                  <label for="settings-base-url">{t('model.baseUrl')}</label>
                  <input
                    id="settings-base-url"
                    type="url"
                    autocomplete="off"
                    spellcheck="false"
                    placeholder="http://localhost:11434/v1"
                    bind:value={() => baseUrl, (value) => (typedBaseUrl = value)}
                    onkeydown={onAddressKeydown}
                  />
                  <ActionButton id="settings.model.discover" variant="text" tone="secondary" />
                </div>
                <p class="note">{t('model.baseUrlNote')}</p>
              {/if}
              {#if line}
                <div class="status-row">
                  <p class={line.bad ? 'status bad' : 'status'} aria-live="polite">
                    {t(line.key, line.params)}
                    {#if line.detail}<span class="detail">{line.detail}</span>{/if}
                  </p>
                  {#if provider === 'claude_code'}<ActionButton id="model.check" variant="text" tone="secondary" />{/if}
                </div>
              {/if}
              <div class="field">
                <label for={`settings-model-name-${provider}`}>{t('model.name')}</label>
                <input
                  id={`settings-model-name-${provider}`}
                  type="text"
                  list={`settings-models-${provider}`}
                  autocomplete="off"
                  spellcheck="false"
                  placeholder={MODEL_EXAMPLES[provider]}
                  bind:value={() => modelName(provider), (value) => (typedModel[provider] = value)}
                  onkeydown={(event) => onModelKeydown(event, provider)}
                />
                <datalist id={`settings-models-${provider}`}>
                  {#each offered(provider) as choice (choice.id)}<option value={choice.id}>{choice.label}</option>{/each}
                </datalist>
                <ActionButton id={`model.use.${provider}`} variant="text" tone="secondary" />
              </div>
              {#if refused?.provider === provider}
                <p class="bad" role="alert">{failureMessage(refused.failure.code)} {refused.failure.detail}</p>
              {/if}
              {#if key}
                <div class="field key">
                  <span class="label">{t('keys.label')}</span>
                  <span class={key.saved === null ? 'state bad' : 'state'} aria-live="polite">{t(status(key.saved))}</span>
                  <input
                    type="password"
                    autocomplete="off"
                    spellcheck="false"
                    aria-label={t('keys.field', { provider: t(providerName(key.provider)) })}
                    placeholder={provider === 'openai_compatible' ? t('model.local.key') : t('keys.placeholder')}
                    bind:value={typed[key.provider]}
                    onkeydown={(event) => onkeydown(event, key.provider)}
                  />
                  <ActionButton id={`keys.save.${key.provider}`} variant="text" tone="secondary" />
                  <ActionButton id={`keys.remove.${key.provider}`} variant="text" tone="secondary" />
                </div>
              {/if}
              <CapabilitiesTable {provider} />
              <CostsSection {provider} />
            </div>
          {/each}
          <p class="note">{t('keys.where')}</p>
          <ModelTest />
          <!-- F-209: the limits of each AI turn. -->
          <div class="card limits" role="group" aria-labelledby="settings-limits">
            <h4 id="settings-limits">{t('limits.title')}</h4>
            <p class="note">{t('limits.about')}</p>
            {#each LIMIT_FIELDS as field (field.name)}
              <div class="field">
                <label for={`settings-limit-${field.name}`}>{t(field.label)}</label>
                <!-- A text field, as a number field would rewrite `0.` while the user still types. The core checks the range. -->
                <input
                  id={`settings-limit-${field.name}`}
                  type="text"
                  inputmode="decimal"
                  autocomplete="off"
                  aria-invalid={typedNumber(field.name) === null || notWhole(field.name)}
                  bind:value={() => limitText(field.name), (value) => (typedLimits[field.name] = value)}
                  onkeydown={onLimitKeydown}
                />
              </div>
            {/each}
            <p class="note">{t('limits.cost.about')}</p>
            {#if LIMIT_FIELDS.some((f) => typedNumber(f.name) === null)}
              <p class="bad" role="alert">{t('costs.number')}</p>
            {/if}
            {#if LIMIT_FIELDS.some((f) => notWhole(f.name))}
              <p class="bad" role="alert">{t('limits.whole')}</p>
            {/if}
            {#if core.chat.model && !core.chat.priced}
              <p class="status bad">{t('limits.cost.unpriced', { model: core.chat.model })}</p>
            {/if}
            {#if limitsFailure}
              <p class="bad" role="alert">
                {limitsFailure.code === 'io' ? t('limits.notKept') : failureMessage(limitsFailure.code)}
                {limitsFailure.detail}
              </p>
            {/if}
            <div class="field">
              <span class="spacer"></span>
              <ActionButton id="settings.limits.save" variant="text" tone="secondary" />
            </div>
          </div>
          <!-- F-206: the assistant looks at what it built; the switch is for who counts tokens. -->
          <div class="card limits" role="group" aria-labelledby="settings-looks">
            <h4 id="settings-looks">{t('looks.title')}</h4>
            <p class="note">{t('looks.about')}</p>
            {#if core.chat.model && !core.chat.abilities.images}
              <p class="note">{t('looks.noImages', { model: core.chat.model })}</p>
            {/if}
            {#if core.looksNotKept}<p class="bad" role="alert">{t('looks.notKept')}</p>{/if}
            <div class="field">
              <div class="options"><ActionButton id="assistant.looks" variant="text" /></div>
            </div>
          </div>
        {:else if section === 'materials'}
          <MaterialsSettings />
        {:else if section === 'programs'}
          <ProgramsSection />
        {:else if section === 'privacy'}
          <div class="choice" role="group" aria-labelledby="settings-local-only">
            <span id="settings-local-only">{t('privacy.localOnlyTitle')}</span>
            <div class="options">
              <ActionButton id="privacy.localOnly" variant="text" />
            </div>
          </div>
          {#if core.privacy.settings_error}
            <p class="bad" role="alert">{t('privacy.settingsError', { detail: core.privacy.settings_error })}</p>
          {/if}
          <h4 id="settings-log">{t('privacy.log')}</h4>
          {#if core.privacy.connections.length === 0}
            <p class="empty">{t('privacy.logEmpty')}</p>
          {:else}
            <table class="log" aria-labelledby="settings-log">
              <thead>
                <tr>
                  <th scope="col">{t('privacy.at')}</th>
                  <th scope="col">{t('privacy.host')}</th>
                  <th scope="col">{t('privacy.purpose')}</th>
                  <th scope="col">{t('privacy.mode')}</th>
                  <th scope="col">{t('privacy.result')}</th>
                </tr>
              </thead>
              <tbody>
                {#each core.privacy.connections as c, i (i)}
                  <tr>
                    <td class="num">{c.at}</td>
                    <td>{c.host}:{c.port}</td>
                    <td>{c.purpose}</td>
                    <td>{t(c.local_only ? 'privacy.modeLocal' : 'privacy.modeOpen')}</td>
                    <td class={c.allowed ? '' : 'bad'}>{t(!c.allowed ? 'privacy.refused' : c.open ? 'privacy.open' : 'privacy.sent')}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
            {#if core.privacy.dropped > 0}
              <p class="note">{t('privacy.dropped', { count: String(core.privacy.dropped) })}</p>
            {/if}
          {/if}
          <p class="note">{t('privacy.outside')}</p>
        {:else}
          <PrintersSection />
          <SplitSection />
          <SlicerSection />
          <CalibrationSection />
        {/if}
      </section>
    </div>
  </div>
</Modal>

<style>
  .frame {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 10px 10px 10px 18px;
    border-bottom: 1px solid var(--border);
  }
  h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }
  .body {
    flex: 1;
    display: flex;
    min-height: 0;
  }
  .side {
    width: 210px;
    flex: none;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    padding: 10px;
    border-right: 1px solid var(--border);
    background: var(--sunken);
    overflow-y: auto;
  }
  nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .group {
    padding: 2px 10px;
    font-size: 11px;
    font-weight: 600;
    color: var(--muted);
  }
  .group ~ .group {
    margin-top: 10px;
  }
  .side :global(.tb) {
    justify-content: flex-start;
    text-align: left;
    padding: 7px 10px;
    color: var(--muted);
  }
  nav :global(.tb[aria-pressed='true']) {
    color: var(--text);
    background: var(--raised);
    box-shadow: var(--elev-1);
  }
  .report {
    padding-top: 8px;
    border-top: 1px solid var(--divider);
    display: flex;
    flex-direction: column;
  }
  /* The section is a well, so its cards stand out of it. It is a container,
     so that what stays in view while it scrolls can be as high as it is. */
  section {
    flex: 1;
    container-type: size;
    padding: 18px 22px;
    overflow-y: auto;
    background: var(--well);
  }
  h3 {
    margin: 0 0 8px;
    font-size: 14px;
    font-weight: 600;
  }
  .empty {
    margin: 0;
    color: var(--muted);
  }
  .choice {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 8px 0;
  }
  .choice > span {
    width: 120px;
    color: var(--muted);
  }
  .options {
    display: flex;
    gap: 2px;
    padding: 2px;
    border-radius: 8px;
    background: var(--sunken);
  }
  .options :global(.tb) {
    color: var(--muted);
  }
  .options :global(.tb[aria-pressed='true']) {
    color: var(--text);
    background: var(--raised);
    box-shadow: var(--elev-1);
  }
  h4 {
    margin: 8px 0 0;
    font-size: 13px;
  }
  .log {
    border-collapse: collapse;
    font-size: 12px;
    width: 100%;
  }
  .log th,
  .log td {
    text-align: left;
    padding: 4px 8px 4px 0;
    border-bottom: 1px solid var(--divider);
    overflow-wrap: anywhere;
  }
  .log thead th {
    font-weight: 500;
    color: var(--muted);
  }
  .num {
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .bad {
    color: var(--bad);
  }
  .note {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
  }
  .in-use {
    margin: 8px 0 12px;
  }
  /* The card's look comes from app.css; this is its layout. */
  .card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px 14px;
    margin-bottom: 12px;
  }
  .card-head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .card-head h4 {
    margin: 0;
  }
  .test {
    margin-left: auto;
  }
  .badge {
    padding: 1px 6px;
    border-radius: 999px;
    font-size: 11px;
    color: var(--accent);
    background: var(--accent-soft);
  }
  .status-row {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .status {
    flex: 1;
    margin: 0;
    font-size: 12px;
    display: flex;
    flex-direction: column;
  }
  .status.bad {
    color: var(--warn);
  }
  .detail {
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .field {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .field > label,
  .field > .label {
    width: 110px;
    flex: none;
    color: var(--muted);
  }
  .field input {
    flex: 1;
    min-width: 0;
    font: inherit;
    color: var(--text);
    padding: 4px 8px;
    background: var(--card);
    border: 1px solid var(--input-border);
    border-radius: 6px;
  }
  .key .state {
    width: 110px;
    flex: none;
    font-size: 12px;
    color: var(--muted);
  }
  .key .state.bad {
    color: var(--bad);
  }
  .limits {
    margin-top: 12px;
  }
  .limits h4 {
    margin: 0;
  }
  .limits input {
    flex: 0 1 160px;
    font-variant-numeric: tabular-nums;
  }
  .spacer {
    flex: 1;
  }

</style>
