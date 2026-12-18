<script lang="ts">
  // Settings (spec section 7): AI providers, printers and calibration,
  // materials, the component library, and privacy with the local-only switch
  // and the connection log. Each section fills in with its own feature; until
  // then it says what is missing.
  import { getContext } from 'svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { SETTINGS_SECTIONS, type View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';
  import Modal from './Modal.svelte';

  const view = getContext<View>('view');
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
        <p class="empty">{t(`settings.${section}.empty`)}</p>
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
</style>
