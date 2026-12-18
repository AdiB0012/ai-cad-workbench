<script lang="ts">
  // Settings (spec section 7): general, with the theme and the language; AI
  // providers; printers and calibration; materials; the component library;
  // privacy with the local-only switch and the connection log. Each section
  // fills in with its own feature; until then it says what is missing.
  // F-306: the AI providers section saves each provider's API key in the OS
  // keychain. A key goes to the core once and is not kept here; the window
  // only learns whether the keychain holds one.
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { CoreState } from '../lib/core-state.svelte';
  import { KEY_PROVIDERS, providerName } from '../lib/project-actions';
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
</style>
