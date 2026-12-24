<script lang="ts">
  // What the last change of target did (F-805): the parts whose status
  // changed, the checks that came out otherwise, and the hole and fit sizes
  // that moved, above the parts' checks. The core compares and keeps the
  // list; it stays until the user closes it or the target changes again.
  import { getContext, tick, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { partName } from '../lib/names.svelte';
  import { groupLine, isChanged, partLines, standingLine, summaryLine, unchangedLine } from '../lib/target-change';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  const change = $derived(core.targetChange);
  const unchanged = $derived(change && unchangedLine(change));

  let root = $state<HTMLElement>();
  let head = $state<HTMLElement>();

  /** Takes the focus, for a click whose button the change took away. */
  export function focus(): void {
    root?.focus();
  }

  // The picker's Change asks to see what it did (F-800).
  $effect(() => {
    if (view.reveal !== 'targetChange' || !head) return;
    untrack(() => (view.reveal = null));
    void tick().then(() => head?.scrollIntoView({ block: 'nearest' }));
  });

  async function dismiss(): Promise<void> {
    const within = root?.contains(document.activeElement);
    await core.dismissTargetChange();
    await tick();
    // The button went with the list; the focus stays where the list was.
    if (within && !core.targetChange) focus();
  }

  $effect.pre(() =>
    actions.register({
      id: 'change.close',
      label: () => 'change.close',
      title: () => 'change.closeTitle',
      enabled: () => core.targetChange !== null,
      run: () => void dismiss(),
    }),
  );
</script>

<div class={{ change }} role={change ? 'group' : undefined} aria-label={change ? t('change.title') : undefined} tabindex="-1" data-testid="target-change" bind:this={root}>
  <div class="head" bind:this={head}>
    <!-- Always there, so a screen reader announces the summary when it comes and once the checks end. -->
    <div class="summary" role="status">
      {#if change}
        <strong>{t('change.title')}</strong>
        <span>{summaryLine(change)}</span>
      {/if}
    </div>
    {#if change}<ActionButton id="change.close"><Icon name="close" /></ActionButton>{/if}
  </div>
  {#if change}
    {#each change.groups as group, i (i)}
      <p class="line">{groupLine(group)}</p>
      <ul>
        {#each group.parts.filter(isChanged) as part (part.part)}
          <li data-part={part.part}>
            <span class="name">{partName(part.part)}</span>
            <span class="standing">{standingLine(part)}</span>
            {#if partLines(part).length > 0}
              <ul class="lines">
                {#each partLines(part) as line, n (n)}
                  <li>
                    {#if line.badge}<span class={['badge', line.badge]} aria-hidden="true"></span>{/if}
                    {line.text}
                  </li>
                {/each}
              </ul>
            {/if}
          </li>
        {/each}
      </ul>
    {/each}
    {#if unchanged}<p class="line">{unchanged}</p>{/if}
  {/if}
</div>

<style>
  .change {
    margin: 6px 0 8px;
    padding: 4px 6px 8px 10px;
    border: 1px solid var(--input-border);
    border-radius: 8px;
    background: var(--raised);
    overflow-wrap: anywhere;
  }
  .change:focus {
    outline: none;
  }
  .change:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .summary {
    flex: 1;
    display: flex;
    flex-wrap: wrap;
    gap: 0 10px;
  }
  .line {
    margin: 2px 0;
    font-size: 12px;
    color: var(--muted);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  /* The name as wide as a check's label below; what changed beside it. */
  li[data-part] {
    display: grid;
    grid-template-columns: minmax(0, 170px) minmax(0, 1fr);
    gap: 0 12px;
    padding: 4px 0;
  }
  .name {
    font-weight: 600;
  }
  .lines {
    grid-column: 2;
    font-size: 12px;
    color: var(--muted);
  }
  .lines li {
    padding: 1px 0;
  }
  .badge {
    display: inline-block;
    box-sizing: border-box;
    width: 8px;
    height: 8px;
    margin-right: 5px;
    border-radius: 50%;
  }
  .badge.pass {
    background: var(--ok);
  }
  .badge.warn {
    background: var(--warn);
  }
  .badge.fail {
    background: var(--bad);
  }
  .badge.note,
  .badge.none {
    border: 1.5px solid var(--muted);
  }
</style>
