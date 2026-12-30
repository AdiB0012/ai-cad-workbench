<script lang="ts">
  // Settings > Printers and calibration, what the app does when a part is too
  // big for its printer (F-804): nothing, ask, or split it by itself. The
  // choice is the user's, for every project.
  import { getContext } from 'svelte';
  import type { SplitMode } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t, type MessageKey } from '../lib/i18n/index.svelte';

  const core = getContext<CoreState>('core');

  const MODES: [SplitMode, MessageKey, MessageKey][] = [
    ['off', 'splitMode.off', 'splitMode.offAbout'],
    ['ask', 'splitMode.ask', 'splitMode.askAbout'],
    ['auto', 'splitMode.auto', 'splitMode.autoAbout'],
  ];
  const mode = $derived(core.splitting.mode);
</script>

<section aria-labelledby="settings-split">
  <h4 id="settings-split">{t('splitMode.title')}</h4>
  <p class="note">{t('splitMode.about')}</p>
  <div class="choices" role="radiogroup" aria-labelledby="settings-split">
    {#each MODES as [id, name, about] (id)}
      <label class="option" class:on={mode === id}>
        <input type="radio" name="split-mode" value={id} checked={mode === id} onchange={() => void core.setSplitMode(id)} />
        <span class="what">
          <span class="name">{t(name)}</span>
          <span class="detail">{t(about)}</span>
        </span>
      </label>
    {/each}
  </div>
</section>

<style>
  section {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-bottom: 16px;
  }
  h4 {
    margin: 0;
    font-size: 13px;
  }
  .note {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
  }
  .choices {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .option {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: 7px;
    background: var(--well);
    cursor: pointer;
  }
  .option.on {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .option input {
    margin: 2px 0 0;
    accent-color: var(--accent);
  }
  .option:has(input:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .option input:focus-visible {
    outline: none;
  }
  .what {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .name {
    font-weight: 500;
  }
  .detail {
    font-size: 12px;
    color: var(--muted);
  }
</style>
