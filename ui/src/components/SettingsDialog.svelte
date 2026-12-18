<script lang="ts">
  // Settings (spec section 7): general, with the theme and the language; AI
  // providers; printers and calibration; materials; the component library;
  // privacy with the local-only switch and the connection log. Each section
  // fills in with its own feature; until then it says what is missing.
  import { getContext } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { LOCALES, t } from '../lib/i18n/index.svelte';
  import { SETTINGS_SECTIONS, THEMES, type View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';
  import Modal from './Modal.svelte';

  const view = getContext<View>('view');
  const core = getContext<CoreState>('core');
  const section = $derived(view.settingsSection);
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
  .note {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
  }
</style>
