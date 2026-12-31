<script lang="ts">
  // The model menu in the chat's composer (spec section 7; F-300, F-313,
  // UC-08): the button names the model the assistant talks to and where it
  // runs. A small menu opens above it with the models of that source; each
  // other source has a row of its own whose submenu lists its models, so
  // switching the model and where it runs is one pick. Claude runs on the
  // user's own plan through their Claude Code, or with an API key; a local
  // model runs on a server such as Ollama. The conversation goes on with
  // the new model. Local-only mode turns off what would leave this computer
  // (F-304). Setting up keys, Claude Code and servers stays in Settings.
  import { getContext, tick } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { ModelProvider } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { failureMessage, t } from '../lib/i18n/index.svelte';
  import { answerFrom, foundAt, planStatus, serverStatus, type StatusLine } from '../lib/model-status';
  import { cutOff, MODEL_PROVIDERS, modelLabel, sourceName } from '../lib/project-actions';
  import type { View } from '../lib/view.svelte';
  import Icon from './Icon.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');

  /** How many models the digit keys pick, as 1 to 9. */
  const DIGITS = 9;

  let open = $state(false);
  /** The source whose submenu is open, if any. */
  let more = $state<ModelProvider | null>(null);
  /** Where the menu and the open submenu sit in the window. They float above
   *  the panels, so a narrow panel does not cut them off. */
  type Place = { left: number | null; right: number | null; bottom: number };
  let place = $state<Place>({ left: 0, right: null, bottom: 0 });
  let flyPlace = $state<Place>({ left: 0, right: null, bottom: 0 });
  let button = $state<HTMLButtonElement>();
  let menu = $state<HTMLElement>();

  const models = $derived(core.models);
  const localOnly = $derived(core.privacy.local_only);

  /** The source the menu lists first: the one in use, or the first that can be used. */
  const current = $derived<ModelProvider>(models.provider ?? (models.claude_code.found ? 'claude_code' : 'anthropic'));
  const others = $derived(MODEL_PROVIDERS.filter((p) => p !== current));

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
  function status(provider: ModelProvider): { text: string; detail?: string; bad?: boolean } {
    if (cutOff(models, provider, localOnly)) {
      if (provider !== 'openai_compatible') return { text: t('model.cloudOff') };
      return { text: failureMessage('local_only'), bad: true };
    }
    if (provider === 'anthropic') {
      const saved = core.keys.providers.find((k) => k.provider === 'anthropic')?.saved;
      return saved === false ? { text: t('model.api.noKey'), bad: true } : { text: t('model.api.ready') };
    }
    const line: StatusLine =
      provider === 'claude_code' ? planStatus(models) : serverStatus(models, models.openai_compatible.base_url);
    return { text: t(line.key, line.params), detail: line.detail, bad: line.bad };
  }

  /** The status the menu shows for the source in use: only what needs the user, or that the list is cut. */
  const currentStatus = $derived.by(() => {
    const line = status(current);
    if (line.bad || cutOff(models, current, localOnly)) return line;
    if (current === 'claude_code' && (!models.claude_code.looked || models.claude_code.version === null)) return line;
    if (current === 'openai_compatible') {
      const answer = answerFrom(models, models.openai_compatible.base_url);
      if (!answer || answer.total > answer.models.length) return line;
    }
    return null;
  });

  /** The action that helps a source along: asking Claude Code again, or the server for its models. */
  function helper(provider: ModelProvider): string | null {
    if (provider === 'claude_code') return 'model.check';
    if (provider === 'openai_compatible') return 'model.discover';
    return null;
  }

  /** Asks what `provider` needs to know, once: whether Claude Code is
   *  signed in, or the server's models. Gives the ask, or null when nothing
   *  was asked. */
  function askFor(provider: ModelProvider): Promise<boolean> | null {
    if (cutOff(models, provider, localOnly)) return null;
    if (provider === 'claude_code') {
      const plan = models.claude_code;
      if (plan.found && plan.version === null && plan.error === null) return core.checkClaudeCode();
    } else if (provider === 'openai_compatible') {
      const server = models.openai_compatible;
      if (!answerFrom(models, server.base_url)) return core.discoverModels(server.base_url);
    }
    return null;
  }

  /** The menu items `within` holds that can take the focus, in order, without those of a submenu. */
  function items(within: HTMLElement | null | undefined): HTMLElement[] {
    if (!within) return [];
    return [...within.querySelectorAll<HTMLElement>('[role^="menuitem"]:not([disabled])')].filter(
      (item) => item.closest('[role="menu"]') === within,
    );
  }

  function submenu(): HTMLElement | null {
    return menu?.querySelector<HTMLElement>('.flyout') ?? null;
  }

  function toggle(): void {
    if (open) {
      close();
      return;
    }
    more = null;
    askFor(current);
    placeMenu();
    open = true;
    void tick().then(() => {
      placeMenu();
      const start = items(menu).find((item) => item.getAttribute('aria-checked') === 'true') ?? items(menu)[0];
      start?.focus();
    });
  }

  function close(): void {
    if (!open) return;
    open = false;
    more = null;
    button?.focus();
  }

  /** The gap between the window's edge and a menu. */
  const EDGE = 4;

  /** Puts the menu right above the button, inside the window. Without room
   *  on the right it keeps to the window's right edge. */
  function placeMenu(): void {
    if (!button) return;
    const at = button.getBoundingClientRect();
    const width = menu?.offsetWidth ?? 0;
    const bottom = window.innerHeight - at.top + 6;
    place =
      at.left + width > window.innerWidth - EDGE
        ? { left: null, right: EDGE, bottom }
        : { left: Math.max(EDGE, at.left), right: null, bottom };
  }

  /** Puts the open submenu beside its row: on the right, or on the left for
   *  want of room. It keeps to the menu's edge while its contents change. */
  function placeMore(provider: ModelProvider): void {
    const row = menu?.querySelector<HTMLElement>(`[data-more="${provider}"]`);
    if (!menu || !row) return;
    const outer = menu.getBoundingClientRect();
    const width = submenu()?.offsetWidth ?? 0;
    const bottom = Math.max(EDGE, window.innerHeight - row.getBoundingClientRect().bottom - EDGE);
    flyPlace =
      outer.right + EDGE + width > window.innerWidth - EDGE
        ? { left: null, right: window.innerWidth - outer.left + EDGE, bottom }
        : { left: outer.right + EDGE, right: null, bottom };
  }

  /** A place as the menu's style takes it. */
  function px(value: number | null): string | undefined {
    return value === null ? undefined : `${value}px`;
  }

  /** Opens `provider`'s submenu; with `focus`, the focus goes to its first item. */
  function showMore(provider: ModelProvider, focus: boolean): void {
    let asked: Promise<boolean> | null = null;
    if (more !== provider) {
      placeMore(provider);
      more = provider;
      asked = askFor(provider);
    }
    let first: HTMLElement | undefined;
    void tick().then(() => {
      placeMore(provider);
      first = focus ? items(submenu())[0] : undefined;
      first?.focus();
    });
    // The server named its models after the focus went in: the focus moves
    // on from the item that asks again to the first model, if it is still there.
    void asked?.then(async () => {
      await tick();
      if (more !== provider) return;
      placeMore(provider);
      const top = items(submenu())[0];
      if (first && document.activeElement === first && top !== first) top?.focus();
    });
  }

  // The window changed size: the menu follows its button.
  function onresize(): void {
    if (!open) return;
    placeMenu();
    if (more) placeMore(more);
  }

  function hideMore(): void {
    const provider = more;
    more = null;
    if (provider) menu?.querySelector<HTMLElement>(`[data-action="model.more.${provider}"]`)?.focus();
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
          more = null;
          view.openSettings('providers');
        },
      }),
      ...MODEL_PROVIDERS.map((provider) =>
        actions.register({
          id: `model.more.${provider}`,
          label: () => sourceName(models, provider),
          title: () => 'model.moreTitle',
          params: () => ({ provider: t(sourceName(models, provider)) }),
          palette: false,
          pressed: () => more === provider,
          // The mouse opened it as it came over the row, so the click that follows must not close it.
          run: () => showMore(provider, true),
        }),
      ),
    ];
    return () => removes.forEach((remove) => remove());
  });

  // Each model the menu lists is an action of its own, so the palette can
  // switch to it too (NF-20). A server in the cloud may offer a hundred:
  // only a local server's models join the palette.
  $effect.pre(() => {
    const removes = MODEL_PROVIDERS.flatMap((provider) =>
      choices(provider).map((choice) =>
        actions.register({
          id: `model.pick.${provider}.${choice.id}`,
          label: () => 'model.pick',
          title: () => 'model.pickTitle',
          params: () => ({ model: choice.label, provider: t(sourceName(models, provider)) }),
          palette: provider !== 'openai_compatible' || models.openai_compatible.local,
          enabled: () => usable(provider),
          pressed: () => picked(provider, choice.id),
          run: () => void pick(provider, choice.id),
        }),
      ),
    );
    return () => removes.forEach((remove) => remove());
  });

  function onkeydown(event: KeyboardEvent): void {
    const flyout = submenu();
    const inFlyout = !!flyout?.contains(document.activeElement);
    const list = items(inFlyout ? flyout : menu);
    const focused = document.activeElement as HTMLElement | null;
    const at = focused ? list.indexOf(focused) : -1;
    switch (event.key) {
      case 'Escape':
        event.preventDefault();
        event.stopPropagation();
        if (inFlyout) hideMore();
        else close();
        return;
      case 'ArrowDown':
      case 'ArrowUp': {
        if (list.length === 0) return;
        event.preventDefault();
        const next = event.key === 'ArrowDown' ? at + 1 : at - 1;
        list[(next + list.length) % list.length]?.focus();
        return;
      }
      case 'ArrowRight': {
        const provider = focused?.dataset.more as ModelProvider | undefined;
        if (provider && !inFlyout) {
          event.preventDefault();
          showMore(provider, true);
        }
        return;
      }
      case 'ArrowLeft':
        if (inFlyout) {
          event.preventDefault();
          hideMore();
        }
        return;
      default:
        // 1 to 9 pick the listed models of the source in use.
        if (!inFlyout && /^[1-9]$/.test(event.key) && !event.ctrlKey && !event.metaKey && !event.altKey) {
          const choice = choices(current)[Number(event.key) - 1];
          if (choice && usable(current)) {
            event.preventDefault();
            actions.run(`model.pick.${current}.${choice.id}`);
          }
        }
    }
  }

  // A click or a focus outside the menu closes it.
  function onoutside(event: Event): void {
    if (!open) return;
    const target = event.target as Node | null;
    if (target && (menu?.contains(target) || button?.contains(target))) return;
    open = false;
    more = null;
  }

  // Escape closes the menu wherever the focus is, also on the button.
  function ondocumentkey(event: KeyboardEvent): void {
    if (!open || event.key !== 'Escape' || menu?.contains(event.target as Node)) return;
    event.preventDefault();
    event.stopPropagation();
    close();
  }
</script>

<svelte:document onpointerdown={onoutside} onfocusin={onoutside} onkeydown={ondocumentkey} />
<svelte:window {onresize} />

{#snippet row(provider: ModelProvider, choice: { id: string; label: string }, digit: number | null)}
  <button
    type="button"
    role="menuitemradio"
    class="item"
    data-action={`model.pick.${provider}.${choice.id}`}
    aria-checked={picked(provider, choice.id)}
    title={t('model.pickTitle', { model: choice.label, provider: t(sourceName(models, provider)) })}
    disabled={!usable(provider)}
    tabindex="-1"
    onclick={() => actions.run(`model.pick.${provider}.${choice.id}`)}
    onpointerenter={() => {
      if (provider === current) more = null;
    }}
  >
    <span class="label">{choice.label}</span>
    <span class="end" aria-hidden="true">
      {#if picked(provider, choice.id)}<Icon name="check" size={14} />{:else if digit !== null}{digit}{/if}
    </span>
  </button>
{/snippet}

{#snippet note(line: { text: string; detail?: string; bad?: boolean })}
  <p class={['note', line.bad && 'bad']} aria-live="polite">
    {line.text}
    {#if line.detail}<span class="detail">{line.detail}</span>{/if}
  </p>
{/snippet}

{#snippet help(provider: ModelProvider)}
  {@const id = helper(provider)}
  {#if id}
    {@const action = actions.get(id)}
    <button
      type="button"
      role="menuitem"
      class="item quiet"
      data-action={id}
      title={t((action.title ?? action.label)(), action.params?.())}
      disabled={!(action.enabled?.() ?? true)}
      tabindex="-1"
      onclick={() => actions.run(id)}>{t(action.label(), action.params?.())}</button
    >
  {/if}
{/snippet}

<div class="picker">
  <button
    bind:this={button}
    type="button"
    class="trigger"
    data-testid="model-menu"
    data-action="model.menu"
    aria-haspopup="menu"
    aria-expanded={open}
    title={t('model.menuTitle')}
    onclick={() => actions.run('model.menu')}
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
    <div
      bind:this={menu}
      class="menu"
      role="menu"
      tabindex="-1"
      aria-label={t('model.menuTitle')}
      style:left={px(place.left)}
      style:right={px(place.right)}
      style:bottom={px(place.bottom)}
      {onkeydown}
    >
      <div class="head" role="none">{t(sourceName(models, current))}</div>
      {#if currentStatus}{@render note(currentStatus)}{/if}
      <div class="models" role="group" aria-label={t(sourceName(models, current))}>
        {#each choices(current) as choice, i (choice.id)}
          {@render row(current, choice, i < DIGITS ? i + 1 : null)}
        {/each}
      </div>
      {#if currentStatus?.bad}{@render help(current)}{/if}
      <div class="rule" role="separator"></div>
      {#each others as provider (provider)}
        {@const saved = models[provider].model}
        <div class="more" role="none">
          <button
            type="button"
            role="menuitem"
            class="item"
            data-action={`model.more.${provider}`}
            data-more={provider}
            aria-haspopup="menu"
            aria-expanded={more === provider}
            title={t('model.moreTitle', { provider: t(sourceName(models, provider)) })}
            tabindex="-1"
            onclick={() => actions.run(`model.more.${provider}`)}
            onpointerenter={() => showMore(provider, false)}
          >
            <span class="label">{t(sourceName(models, provider))}</span>
            <span class="hint">{saved ? modelLabel(models, saved) : ''}</span>
            <Icon name="chevronRight" size={12} />
          </button>
          {#if more === provider}
            <div
              class="menu flyout"
              role="menu"
              aria-label={t(sourceName(models, provider))}
              style:left={px(flyPlace.left)}
              style:right={px(flyPlace.right)}
              style:bottom={px(flyPlace.bottom)}
            >
              {@render note(status(provider))}
              {#each choices(provider) as choice (choice.id)}
                {@render row(provider, choice, null)}
              {/each}
              {@render help(provider)}
            </div>
          {/if}
        </div>
      {/each}
      <div class="rule" role="separator"></div>
      <button
        type="button"
        role="menuitem"
        class="item quiet"
        data-action="model.manage"
        title={t('model.manageTitle')}
        tabindex="-1"
        onclick={() => actions.run('model.manage')}
        onpointerenter={() => (more = null)}>{t('model.manage')}</button
      >
    </div>
  {/if}
</div>

<style>
  .picker {
    position: relative;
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
  /* A small menu right above the button, as a desktop menu opens. It
     floats above the panels; the script puts it in place. */
  .menu {
    position: fixed;
    z-index: 20;
    width: max-content;
    min-width: 220px;
    max-width: 300px;
    padding: 4px;
    border: 1px solid var(--card-line);
    border-radius: 10px;
    background: var(--card);
    box-shadow:
      var(--elev-2),
      0 10px 30px var(--shadow);
    display: flex;
    flex-direction: column;
  }
  .menu:focus {
    outline: none;
  }
  .models {
    display: flex;
    flex-direction: column;
    max-height: 280px;
    overflow-y: auto;
  }
  /* A source's submenu opens beside its row. */
  .flyout {
    max-height: min(360px, calc(100vh - 16px));
    overflow-y: auto;
  }
  .head {
    padding: 6px 10px 2px;
    font-size: 11px;
    font-weight: 500;
    color: var(--muted);
  }
  .item {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 30px;
    padding: 4px 10px;
    border: none;
    border-radius: 6px;
    background: none;
    color: var(--text);
    font: inherit;
    font-size: 13px;
    text-align: left;
    cursor: pointer;
  }
  /* The model in use sits a step down, as the mockups mark it. It comes
     first, so the pointer and the focus still show over it. */
  .item[aria-checked='true'] {
    background: var(--sunken);
  }
  /* On the menu's card, --hover is too close to the card in the dark theme:
     the row under the pointer or the focus takes the accent tint. */
  .item:hover:not([disabled]),
  .item:focus-visible,
  .item[aria-expanded='true'] {
    background: var(--accent-soft);
    outline: none;
  }
  .item[disabled] {
    color: var(--muted);
    cursor: default;
  }
  .item.quiet {
    color: var(--muted);
  }
  .item.quiet:hover:not([disabled]),
  .item.quiet:focus-visible {
    color: var(--text);
  }
  .label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .end {
    width: 14px;
    flex: none;
    display: inline-flex;
    justify-content: flex-end;
    font-size: 12px;
    color: var(--muted);
  }
  .item[aria-checked='true'] .end {
    color: var(--accent);
  }
  .hint {
    font-size: 12px;
    color: var(--muted);
    white-space: nowrap;
    max-width: 120px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .note {
    margin: 2px 10px 4px;
    max-width: 260px;
    font-size: 12px;
    line-height: 1.4;
    color: var(--muted);
    display: flex;
    flex-direction: column;
  }
  .note.bad {
    color: var(--warn);
  }
  .detail {
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .rule {
    height: 1px;
    margin: 4px 6px;
    background: var(--divider);
  }
</style>
