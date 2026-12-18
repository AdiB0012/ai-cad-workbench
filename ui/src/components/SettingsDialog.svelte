<script lang="ts">
  // Settings (spec section 7): general, with the theme and the language; AI
  // providers; printers and calibration; materials; the component library;
  // privacy with the local-only switch and the connection log. Each section
  // fills in with its own feature; until then it says what is missing.
  // F-300: the AI providers section picks the model the assistant talks to,
  // through one of the core's adapters; the conversation goes on with it
  // (UC-08). F-306: it also saves each provider's API key in the OS
  // keychain. A key goes to the core once and is not kept here; the window
  // only learns whether the keychain holds one.
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { Failure, ModelProvider } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { KEY_PROVIDERS, MODEL_PROVIDERS, providerName } from '../lib/project-actions';
  import { failureMessage, LOCALES, t, type MessageKey } from '../lib/i18n/index.svelte';
  import { SETTINGS_SECTIONS, THEMES, type View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';
  import Modal from './Modal.svelte';

  const view = getContext<View>('view');
  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const section = $derived(view.settingsSection);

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
    anthropic: 'claude-opus-5-5',
    openai_compatible: 'qwen3:8b',
  };

  /** The adapter whose settings the form shows, once the user picked one there. */
  let shown = $state<ModelProvider | null>(null);
  const form = $derived<ModelProvider>(shown ?? core.models.provider ?? 'anthropic');
  /** What the user typed for each adapter's model and the server's address, until it is used. */
  let typedModel = $state<Partial<Record<ModelProvider, string>>>({});
  let typedBaseUrl = $state<string | null>(null);
  const modelName = $derived(typedModel[form] ?? core.models[form].model);
  const baseUrl = $derived(typedBaseUrl ?? core.models.openai_compatible.base_url);
  let using = $state(false);
  /** Why the core refused the last pick, until the next one works. */
  let refused = $state<Failure | null>(null);
  /** Why the settings file did not keep the last pick, which the core uses all the same. */
  let notKept = $state<Failure | null>(null);

  async function useModel(): Promise<void> {
    const provider = form;
    using = true;
    try {
      const ok = await core.setModel(provider, modelName, provider === 'openai_compatible' ? baseUrl : null);
      // `io` says only that the settings file did not keep the pick: the
      // core uses it until the app closes.
      const failure = ok ? null : core.failure;
      if (ok || failure?.code === 'io') {
        // The fields show what the core holds.
        typedModel[provider] = undefined;
        if (provider === 'openai_compatible') typedBaseUrl = null;
        shown = null;
        refused = null;
        notKept = failure;
      } else {
        refused = failure;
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
        id: `model.provider.${provider}`,
        label: () => providerName(provider),
        title: () => 'model.providerTitle',
        params: () => ({ provider: t(providerName(provider)) }),
        palette: false,
        pressed: () => form === provider,
        run: () => (shown = provider),
      }),
    );
    removes.push(
      actions.register({
        id: 'model.use',
        label: () => 'model.use',
        title: () => 'model.useTitle',
        params: () => ({ provider: t(providerName(form)) }),
        palette: false,
        enabled: () =>
          !using && modelName.trim() !== '' && (form !== 'openai_compatible' || baseUrl.trim() !== ''),
        run: () => void useModel(),
      }),
    );
    return () => removes.forEach((remove) => remove());
  });

  function onModelKeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.isComposing) {
      event.preventDefault();
      actions.run('model.use');
    }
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
      <nav aria-label={t('settings.sections')}>
        {#each SETTINGS_SECTIONS as item (item)}
          <ActionButton id={`settings.section.${item}`} variant="text" />
        {/each}
      </nav>
      <section aria-labelledby="settings-section-title">
        <h3 id="settings-section-title">{t(`settings.${section}`)}</h3>
        {#if section === 'general'}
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
        {:else if section === 'providers'}
          <h4 id="settings-model">{t('model.title')}</h4>
          <p class="note">{t('model.where')}</p>
          <p class="in-use" data-testid="model-in-use" aria-live="polite">
            {#if core.models.provider && core.chat.model}
              {t('model.inUse', { model: core.chat.model, provider: t(providerName(core.models.provider)) })}
            {:else if core.chat.model}
              {t('model.inUseAlone', { model: core.chat.model })}
            {:else if core.models.provider}
              {t('model.notConnected', { provider: t(providerName(core.models.provider)) })}
            {:else}
              {t('model.none')}
            {/if}
          </p>
          {#if core.models.error}
            <p class="bad" role="alert">{failureMessage(core.models.error.code)} {core.models.error.detail}</p>
          {/if}
          <div class="model" role="group" aria-labelledby="settings-model">
            <div class="choice" role="group" aria-labelledby="settings-model-provider">
              <span id="settings-model-provider">{t('model.provider')}</span>
              <div class="options">
                {#each MODEL_PROVIDERS as provider (provider)}
                  <ActionButton id={`model.provider.${provider}`} variant="text" />
                {/each}
              </div>
            </div>
            <label class="field">
              <span>{t('model.name')}</span>
              <input
                type="text"
                autocomplete="off"
                spellcheck="false"
                placeholder={MODEL_EXAMPLES[form]}
                bind:value={() => modelName, (value) => (typedModel[form] = value)}
                onkeydown={onModelKeydown}
              />
            </label>
            {#if form === 'openai_compatible'}
              <label class="field">
                <span>{t('model.baseUrl')}</span>
                <input
                  type="url"
                  autocomplete="off"
                  spellcheck="false"
                  placeholder="http://localhost:11434/v1"
                  bind:value={() => baseUrl, (value) => (typedBaseUrl = value)}
                  onkeydown={onModelKeydown}
                />
              </label>
              <p class="note">{t('model.baseUrlNote')}</p>
            {/if}
            {#if refused}
              <p class="bad" role="alert">{failureMessage(refused.code)} {refused.detail}</p>
            {:else if notKept}
              <p class="bad" role="alert">{t('model.notKept')} {notKept.detail}</p>
            {/if}
            <div class="use">
              <ActionButton id="model.use" variant="text" />
            </div>
          </div>
          <h4 id="settings-keys">{t('keys.title')}</h4>
          <p class="note">{t('keys.where')}</p>
          {#if core.keys.error}
            <p class="bad" role="alert">{failureMessage(core.keys.error.code)} {t('keys.notSaved')}</p>
          {/if}
          <ul class="keys" aria-labelledby="settings-keys">
            {#each core.keys.providers.filter((k) => KEY_PROVIDERS.some((p) => p === k.provider)) as k (k.provider)}
              <li>
                <span class="name">{t(providerName(k.provider))}</span>
                <span class={k.saved === null ? 'state bad' : 'state'} aria-live="polite">{t(status(k.saved))}</span>
                <input
                  type="password"
                  autocomplete="off"
                  spellcheck="false"
                  aria-label={t('keys.field', { provider: t(providerName(k.provider)) })}
                  placeholder={t('keys.placeholder')}
                  bind:value={typed[k.provider]}
                  onkeydown={(event) => onkeydown(event, k.provider)}
                />
                <ActionButton id={`keys.save.${k.provider}`} variant="text" />
                <ActionButton id={`keys.remove.${k.provider}`} variant="text" />
              </li>
            {/each}
          </ul>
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
                    <td class={c.allowed ? '' : 'bad'}>{t(c.allowed ? 'privacy.sent' : 'privacy.refused')}</td>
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
          <p class="empty">{t(`settings.${section}.empty`)}</p>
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
  nav {
    width: 210px;
    flex: none;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 10px;
    border-right: 1px solid var(--border);
    background: var(--sunken);
  }
  nav :global(.tb) {
    justify-content: flex-start;
    text-align: left;
    padding: 7px 10px;
    color: var(--muted);
  }
  nav :global(.tb[aria-pressed='true']) {
    color: var(--text);
    background: var(--panel);
    box-shadow: 0 1px 2px var(--shadow);
  }
  section {
    flex: 1;
    padding: 18px 22px;
    overflow-y: auto;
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
    background: var(--panel);
    box-shadow: 0 1px 2px var(--shadow);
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
  .num {
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .bad {
    color: var(--bad);
  }
  .keys {
    list-style: none;
    margin: 8px 0;
    padding: 0;
  }
  .keys li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 0;
    border-bottom: 1px solid var(--divider);
  }
  .keys .name {
    width: 150px;
    flex: none;
  }
  .keys .state {
    width: 130px;
    flex: none;
    font-size: 12px;
    color: var(--muted);
  }
  .keys .state.bad {
    color: var(--bad);
  }
  .keys input {
    flex: 1;
    min-width: 0;
  }
  .note {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
  }
  .in-use {
    margin: 8px 0 0;
  }
  .model {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: 4px 0 18px;
  }
  .field {
    display: flex;
    align-items: center;
    gap: 16px;
  }
  .field > span {
    width: 120px;
    flex: none;
    color: var(--muted);
  }
  .field input {
    flex: 1;
    min-width: 0;
  }
  .use {
    display: flex;
    justify-content: flex-end;
  }
</style>
