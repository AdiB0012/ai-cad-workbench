<script lang="ts">
  // The model menu in the chat's composer (spec section 7; F-300, F-313,
  // UC-08): the button names the model the assistant talks to and where it
  // runs; the menu switches both in two clicks. Claude runs on the user's
  // own plan through their Claude Code, or with an API key; a local model
  // runs on a server such as Ollama. The conversation goes on with the new
  // model. Local-only mode turns off what would leave this computer
  // (F-304). Setting up keys, Claude Code and servers stays in Settings.
  import { getContext, tick } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { ModelProvider } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { failureMessage, t } from '../lib/i18n/index.svelte';
  import { foundAt, planStatus, serverStatus, type StatusLine } from '../lib/model-status';
  import { cutOff, MODEL_PROVIDERS, modelLabel, sourceName } from '../lib/project-actions';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');

  let open = $state(false);
  /** The provider whose models the menu lists. */
  let tab = $state<ModelProvider>('claude_code');
  let button = $state<HTMLButtonElement>();
  let menu = $state<HTMLElement>();

  const models = $derived(core.models);
  const localOnly = $derived(core.privacy.local_only);

  /** What the button shows: the picked model, where it runs, and whether it is connected. */
  const shown = $derived.by(() => {
    const provider = models.provider;
    if (provider) {
      return {
        label: modelLabel(models, models[provider].model),
        source: t(sourceName(models, provider)),
        connected: core.chat.model !== null,
      };
    }
    return core.chat.model ? { label: core.chat.model, source: null, connected: true } : null;
  });

  /** The models the menu lists for `provider`, by id and name. */
  function choices(provider: ModelProvider): { id: string; label: string }[] {
    if (provider !== 'openai_compatible') return models.claude_models;
    const server = models.openai_compatible;
    const found = foundAt(models, server.base_url);
    // The model in use stays in the list, also when the server did not name it.
    const ids = server.model !== '' && !found.includes(server.model) ? [server.model, ...found] : found;
    return ids.map((id) => ({ id, label: id }));
  }

  function picked(provider: ModelProvider, id: string): boolean {
    return models.provider === provider && models[provider].model === id;
  }

  /** Whether the provider's models can be picked now. */
  function usable(provider: ModelProvider): boolean {
    if (cutOff(models, provider, localOnly)) return false;
    return provider !== 'claude_code' || models.claude_code.found;
  }

  /** One line on the provider's state: what it needs, or that it is ready. */
  const status = $derived.by((): { text: string; detail?: string; bad?: boolean } => {
    if (cutOff(models, tab, localOnly)) {
      if (tab !== 'openai_compatible') return { text: t('model.cloudOff') };
      return { text: failureMessage('local_only'), bad: true };
    }
    if (tab === 'anthropic') {
      const saved = core.keys.providers.find((k) => k.provider === 'anthropic')?.saved;
      return saved === false ? { text: t('model.api.noKey'), bad: true } : { text: t('model.api.ready') };
    }
    const line: StatusLine = tab === 'claude_code' ? planStatus(models) : serverStatus(models, models.openai_compatible.base_url);
    return { text: t(line.key, line.params), detail: line.detail, bad: line.bad };
  });

  /** Asks what the tab's provider needs to know, once: whether Claude Code is signed in, or the server's models. */
  function askFor(provider: ModelProvider): void {
    if (cutOff(models, provider, localOnly)) return;
    if (provider === 'claude_code') {
      const plan = models.claude_code;
      if (plan.found && plan.version === null && plan.error === null) void core.checkClaudeCode();
    } else if (provider === 'openai_compatible') {
      const server = models.openai_compatible;
      if (server.found?.base_url !== server.base_url) void core.discoverModels(server.base_url);
    }
  }

  function show(provider: ModelProvider): void {
    tab = provider;
    askFor(provider);
  }

  function toggle(): void {
    if (open) {
      close();
      return;
    }
    show(models.provider ?? (models.claude_code.found ? 'claude_code' : 'anthropic'));
    open = true;
    void tick().then(() => (menu?.querySelector<HTMLElement>('[aria-pressed="true"]') ?? menu?.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]'))?.focus());
  }

  function close(): void {
    if (!open) return;
    open = false;
    button?.focus();
  }

  async function pick(provider: ModelProvider, id: string): Promise<void> {
    const ok = await core.setModel(provider, id, provider === 'openai_compatible' ? models.openai_compatible.base_url : null);
    // A pick the settings file could not keep is in use all the same; the
    // notice says why it will not last.
    if (ok || core.failure?.code === 'io') close();
    if (provider === 'claude_code') askFor('claude_code');
  }

  $effect.pre(() => {
    const removes = [
      actions.register({
        id: 'model.menu',
        label: () => 'model.menu',
        title: () => 'model.menuTitle',
        run: () => {
          // From the palette, after it has closed and given its focus back.
          void tick().then(toggle);
        },
      }),
      actions.register({
        id: 'model.manage',
        label: () => 'model.manage',
        title: () => 'model.manageTitle',
        palette: false,
        run: () => {
          open = false;
          view.openSettings('providers');
        },
      }),
      ...MODEL_PROVIDERS.map((provider) =>
        actions.register({
          id: `model.tab.${provider}`,
          label: () => sourceName(models, provider),
          title: () => 'model.sources',
          palette: false,
          pressed: () => tab === provider,
          run: () => show(provider),
        }),
      ),
    ];
    return () => removes.forEach((remove) => remove());
  });

  // Each model the menu lists is an action of its own, so the palette can
  // switch to it too (NF-20).
  $effect.pre(() => {
    const removes = MODEL_PROVIDERS.flatMap((provider) =>
      choices(provider).map((choice) =>
        actions.register({
          id: `model.pick.${provider}.${choice.id}`,
          label: () => 'model.pick',
          title: () => 'model.pickTitle',
          params: () => ({ model: choice.label, provider: t(sourceName(models, provider)) }),
          enabled: () => usable(provider),
          pressed: () => picked(provider, choice.id),
          run: () => void pick(provider, choice.id),
        }),
      ),
    );
    return () => removes.forEach((remove) => remove());
  });

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      close();
      return;
    }
    if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return;
    // Up and down move through the listed models.
    const items = [...(menu?.querySelectorAll<HTMLElement>('.choices button:not([disabled])') ?? [])];
    if (items.length === 0) return;
    event.preventDefault();
    const at = items.indexOf(document.activeElement as HTMLElement);
    const next = event.key === 'ArrowDown' ? at + 1 : at - 1;
    items[(next + items.length) % items.length]?.focus();
  }

  // A click or a focus outside the menu closes it.
  function onoutside(event: Event): void {
    if (!open) return;
    const target = event.target as Node | null;
    if (target && (menu?.contains(target) || button?.contains(target))) return;
    open = false;
  }
</script>

<svelte:document onpointerdown={onoutside} onfocusin={onoutside} />

<div class="picker">
  <button
    bind:this={button}
    type="button"
    class="trigger"
    data-testid="model-menu"
    data-action="model.menu"
    aria-haspopup="dialog"
    aria-expanded={open}
    title={t('model.menuTitle')}
    onclick={toggle}
  >
    {#if shown}
      {#if !shown.connected}<span class="dot" aria-hidden="true"></span>{/if}
      <span class="name">{shown.label}</span>
      {#if shown.source}<span class="source">{shown.source}</span>{/if}
    {:else}
      <span class="name">{t('model.menuNone')}</span>
    {/if}
    <Icon name="chevronDown" size={12} />
  </button>
  {#if open}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div bind:this={menu} class="menu" role="dialog" aria-label={t('model.menuTitle')} tabindex="-1" {onkeydown}>
      <div class="tabs" role="tablist" aria-label={t('model.sources')}>
        {#each MODEL_PROVIDERS as provider (provider)}
          <ActionButton id={`model.tab.${provider}`} variant="text" role="tab" />
        {/each}
      </div>
      <p class={['status', status.bad && 'bad']} aria-live="polite">
        {status.text}
        {#if status.detail}<span class="detail">{status.detail}</span>{/if}
      </p>
      <ul class="choices" aria-label={t(sourceName(models, tab))}>
        {#each choices(tab) as choice (choice.id)}
          <li>
            <button
              type="button"
              data-action={`model.pick.${tab}.${choice.id}`}
              aria-pressed={picked(tab, choice.id)}
              title={t('model.pickTitle', { model: choice.label, provider: t(sourceName(models, tab)) })}
              disabled={!usable(tab)}
              onclick={() => actions.run(`model.pick.${tab}.${choice.id}`)}
            >
              <span class="check">{#if picked(tab, choice.id)}<Icon name="check" size={14} />{/if}</span>
              <span class="label">{choice.label}</span>
              {#if choice.label !== choice.id}<span class="id">{choice.id}</span>{/if}
            </button>
          </li>
        {/each}
      </ul>
      <div class="foot">
        {#if tab === 'claude_code'}
          <ActionButton id="model.check" variant="text" />
        {:else if tab === 'openai_compatible'}
          <ActionButton id="model.discover" variant="text" />
        {/if}
        <span class="spacer"></span>
        <ActionButton id="model.manage" variant="text" />
      </div>
    </div>
  {/if}
</div>

<style>
  /* The menu opens over the composer, which places it (AssistantPanel). */
  .picker {
    min-width: 0;
  }
  .trigger {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
    height: 28px;
    padding: 0 8px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    color: var(--text);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .trigger:hover,
  .trigger[aria-expanded='true'] {
    background: var(--hover);
    border-color: var(--border);
  }
  .trigger:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }
  .name {
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .source {
    color: var(--muted);
    white-space: nowrap;
  }
  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--warn);
    flex: none;
  }
  .menu {
    position: absolute;
    bottom: calc(100% + 4px);
    left: 10px;
    right: 10px;
    z-index: 20;
    padding: 8px;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--panel);
    box-shadow: 0 8px 24px var(--shadow);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .menu:focus {
    outline: none;
  }
  .tabs {
    display: flex;
    gap: 2px;
    padding: 2px;
    border-radius: 8px;
    background: var(--sunken);
  }
  .tabs :global(.tb) {
    flex: 1;
    justify-content: center;
    font-size: 12px;
    color: var(--muted);
  }
  .tabs :global(.tb[aria-selected='true']) {
    color: var(--text);
    background: var(--panel);
    box-shadow: 0 1px 2px var(--shadow);
  }
  .status {
    margin: 2px 4px;
    font-size: 12px;
    line-height: 1.4;
    color: var(--muted);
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
  .choices {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: 240px;
    overflow-y: auto;
  }
  .choices button {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 8px;
    border: none;
    border-radius: 6px;
    background: none;
    color: var(--text);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .choices button:hover:not([disabled]),
  .choices button:focus-visible {
    background: var(--hover);
    outline: none;
  }
  .choices button[disabled] {
    color: var(--muted);
    cursor: default;
  }
  .check {
    width: 14px;
    flex: none;
    display: inline-flex;
    color: var(--accent);
  }
  .label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .id {
    margin-left: auto;
    font-size: 11px;
    color: var(--muted);
    white-space: nowrap;
  }
  .foot {
    display: flex;
    align-items: center;
    border-top: 1px solid var(--divider);
    padding-top: 6px;
  }
  .foot :global(.tb) {
    font-size: 12px;
  }
  .spacer {
    flex: 1;
  }
</style>
