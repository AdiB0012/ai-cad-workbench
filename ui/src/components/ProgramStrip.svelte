<script lang="ts">
  // F-310, NF-15: above the conversation while a program from outside is
  // connected: which one, whether it works here, and the button that cuts it
  // off. What it does shows in the conversation itself.
  import { getContext } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { programNames } from '../lib/programs';
  import ActionButton from './ActionButton.svelte';

  const core = getContext<CoreState>('core');
  const connected = $derived(core.clients.connected);
</script>

{#if connected.length > 0}
  <div class="strip" class:works={core.chat.program !== null} role="group" aria-label={t('programs.connected')}>
    <span class="dot" aria-hidden="true"></span>
    <p role="status">
      {core.chat.program === null
        ? t(connected.length === 1 ? 'programs.strip.one' : 'programs.strip.some', { programs: programNames(connected) })
        : t('programs.strip.works', { program: core.chat.program })}
    </p>
    <ActionButton id="programs.cutOff" variant="text" />
  </div>
{/if}

<style>
  .strip {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 4px 6px 4px 14px;
    border-bottom: 1px solid var(--border);
    font-size: 12px;
    color: var(--muted);
  }
  .strip.works {
    color: var(--text);
    background: var(--accent-soft);
  }
  p {
    flex: 1;
    margin: 0;
    overflow-wrap: anywhere;
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--muted);
    flex: none;
  }
  .works .dot {
    background: var(--accent);
  }
</style>
