<script lang="ts">
  // F-310, NF-15: the user's own Claude Code and other programs work in the
  // app through its MCP server. This section of the settings turns that on,
  // off by default, says whether a program can connect, and gives the user
  // what to copy: a command for Claude Code, an entry for Claude Desktop,
  // and the address and the token for any other program. The token goes from
  // the core to the clipboard and never shows here (NF-13).
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { copyText } from '../lib/clipboard';
  import type { ClientsLines, ClientsView, Failure } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { failureMessage, t, type MessageKey } from '../lib/i18n/index.svelte';
  import ActionButton from './ActionButton.svelte';
  import ReportLink from './ReportLink.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const clients = $derived(core.clients);
  const open = $derived(clients.state === 'on');

  const STATES: Record<ClientsView['state'], MessageKey> = {
    off: 'programs.off',
    starting: 'programs.starting',
    on: 'programs.on',
    local_only: 'programs.localOnly',
    failed: 'programs.failed',
  };

  let lines = $state<ClientsLines | null>(null);
  /** Why there is nothing to copy. */
  let failure = $state<Failure | null>(null);
  $effect(() => {
    void core.clientLines().then((answer) => {
      if ('code' in answer) failure = answer;
      else lines = answer;
    });
  });

  /** How long a line says that something was copied. */
  const SAID_MS = 2000;
  const COPIES = ['claude_code', 'claude_desktop', 'address', 'token'] as const;
  type Copy = (typeof COPIES)[number];
  const TITLES: Record<Copy, MessageKey> = {
    claude_code: 'programs.copy.claude_code',
    claude_desktop: 'programs.copy.claude_desktop',
    address: 'programs.copy.address',
    token: 'programs.copy.token',
  };
  /** What was copied last, and whether that worked, for a moment. */
  let copied = $state<{ what: Copy; ok: boolean } | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;

  /** The text of `what`, or `null` when the core has none. */
  async function textOf(what: Copy): Promise<string | null> {
    if (what === 'claude_code' || what === 'claude_desktop') return lines?.[what] ?? null;
    const way = await core.clientWay();
    return 'code' in way ? null : way[what];
  }

  async function copy(what: Copy): Promise<void> {
    const text = await textOf(what);
    const ok = text !== null && (await copyText(text));
    clearTimeout(timer);
    copied = { what, ok };
    timer = setTimeout(() => (copied = null), SAID_MS);
  }

  // The palette leaves them out: what is copied stands here, with what it is for.
  $effect.pre(() => {
    const removes = COPIES.map((what) =>
      actions.register({
        id: `programs.copy.${what}`,
        label: () => 'programs.copy',
        title: () => TITLES[what],
        palette: false,
        enabled: () => (what === 'claude_code' || what === 'claude_desktop' ? lines !== null : open),
        run: () => void copy(what),
      }),
    );
    return () => {
      clearTimeout(timer);
      removes.forEach((remove) => remove());
    };
  });
</script>

{#snippet said(what: Copy)}
  <span class="said" class:bad={copied?.ok === false} role="status">
    {copied?.what === what ? t(copied.ok ? 'programs.copied' : 'programs.notCopied') : ''}
  </span>
{/snippet}

<p class="note about">{t('programs.about')}</p>

<div class="card" role="group" aria-labelledby="settings-programs-switch">
  <h4 id="settings-programs-switch">{t('programs.title')}</h4>
  <div class="row">
    <div class="options"><ActionButton id="programs.switch" variant="text" /></div>
    <p class="state" class:warn={clients.state === 'failed' || clients.state === 'local_only'} aria-live="polite">{t(STATES[clients.state])}</p>
  </div>
  {#if clients.error !== null}
    <p class="bad" role="alert">{clients.error}</p>
    <ReportLink />
  {/if}
  {#if core.privacy.settings_error}
    <p class="bad" role="alert">{t('programs.notKept', { detail: core.privacy.settings_error })}</p>
  {/if}
  {#if clients.connected.length > 0}
    <ul class="connected" aria-label={t('programs.connected')}>
      {#each clients.connected as client (client.id)}
        <!-- It gave its name itself: it shows as text. -->
        <li><span class="dot" class:works={client.works} aria-hidden="true"></span>{t(client.works ? 'programs.works' : 'programs.idle', { program: client.name })}</li>
      {/each}
    </ul>
    <div class="row"><ActionButton id="programs.cutOff" variant="text" tone="secondary" /></div>
  {/if}
</div>

{#if clients.unkept !== null}
  <p class="bad" role="alert">{t('programs.unkept')} <span class="detail">{clients.unkept}</span></p>
{/if}
{#if failure !== null}
  <p class="bad" role="alert">{failureMessage(failure.code)} <span class="detail">{failure.detail}</span></p>
{/if}

<div class="card" role="group" aria-labelledby="settings-programs-code">
  <h4 id="settings-programs-code">{t('programs.claudeCode')}</h4>
  <p class="note">{t('programs.claudeCode.about')}</p>
  {#if lines !== null}<pre>{lines.claude_code}</pre>{/if}
  <div class="row">
    {@render said('claude_code')}
    <ActionButton id="programs.copy.claude_code" variant="text" tone="secondary" />
  </div>
</div>

<div class="card" role="group" aria-labelledby="settings-programs-desktop">
  <h4 id="settings-programs-desktop">{t('programs.claudeDesktop')}</h4>
  <p class="note">{t('programs.claudeDesktop.about')}</p>
  {#if lines !== null}<pre>{lines.claude_desktop}</pre>{/if}
  <div class="row">
    {@render said('claude_desktop')}
    <ActionButton id="programs.copy.claude_desktop" variant="text" tone="secondary" />
  </div>
</div>

<div class="card" role="group" aria-labelledby="settings-programs-other">
  <h4 id="settings-programs-other">{t('programs.other')}</h4>
  <p class="note">{t('programs.other.about')}</p>
  <div class="row">
    <span class="label">{t('programs.address')}</span>
    <code>{clients.address ?? t('programs.closed')}</code>
    {@render said('address')}
    <ActionButton id="programs.copy.address" variant="text" tone="secondary" />
  </div>
  <div class="row">
    <span class="label">{t('programs.token')}</span>
    <span class="hidden">{t(open ? 'programs.token.hidden' : 'programs.closed')}</span>
    {@render said('token')}
    <ActionButton id="programs.copy.token" variant="text" tone="secondary" />
  </div>
</div>

<style>
  .card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px 14px;
    margin-bottom: 12px;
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
  .about {
    margin-bottom: 12px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .state {
    flex: 1;
    margin: 0;
    font-size: 12px;
    color: var(--muted);
  }
  .state.warn {
    color: var(--warn);
  }
  .options {
    display: flex;
    flex: none;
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
  .connected {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .connected li {
    display: flex;
    align-items: center;
    gap: 8px;
    overflow-wrap: anywhere;
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--muted);
    flex: none;
  }
  .dot.works {
    background: var(--accent);
  }
  pre,
  code {
    margin: 0;
    font-family: var(--mono, monospace);
    font-size: 12px;
    overflow-wrap: anywhere;
    user-select: text;
  }
  pre {
    padding: 8px 10px;
    border-radius: 6px;
    background: var(--sunken);
    white-space: pre-wrap;
  }
  .label {
    width: 80px;
    flex: none;
    color: var(--muted);
  }
  code,
  .hidden {
    flex: 1;
    min-width: 0;
  }
  .hidden {
    font-size: 12px;
    color: var(--muted);
  }
  .said {
    flex: 1;
    text-align: right;
    font-size: 12px;
    color: var(--muted);
  }
  code ~ .said,
  .hidden ~ .said {
    flex: none;
  }
  .bad {
    margin: 0 0 12px;
    color: var(--bad);
  }
  .card .bad {
    margin: 0;
  }
  .detail {
    color: var(--muted);
    overflow-wrap: anywhere;
  }
</style>
