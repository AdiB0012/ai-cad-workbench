<script lang="ts">
  // What was measured (F-109): one line for each value, with a button that
  // copies it with its unit, so a length or an angle can go into an expression.
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { copyText } from '../lib/clipboard';
  import { t } from '../lib/i18n/index.svelte';
  import type { Line } from '../lib/viewport/measure';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';

  let { lines }: { lines: Line[] } = $props();

  /** How long a button says that its value was copied. */
  const SAID_MS = 2000;

  const actions = getContext<Actions>('actions');
  /** The line copied last, and whether that worked, for a moment. */
  let copied = $state<{ line: number; ok: boolean } | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;

  const actionOf = (line: number) => `measure.copy.${line}`;

  async function copy(line: number, value: string): Promise<void> {
    const ok = await copyText(value);
    clearTimeout(timer);
    copied = { line, ok };
    timer = setTimeout(() => (copied = null), SAID_MS);
  }

  // Each value's button is an action, so the palette lists it (NF-20): once,
  // where two lines have the same value.
  $effect.pre(() => {
    copied = null;
    const values = lines.map((line) => line.copy);
    const removes = values.flatMap((value, i) =>
      value === undefined
        ? []
        : [
            actions.register({
              id: actionOf(i),
              label: () => {
                if (copied?.line !== i) return 'viewport.measureCopy';
                return copied.ok ? 'viewport.measureCopied' : 'viewport.measureNotCopied';
              },
              palette: values.indexOf(value) === i,
              params: () => ({ value }),
              run: () => void copy(i, value),
            }),
          ],
    );
    return () => removes.forEach((remove) => remove());
  });
  $effect(() => () => clearTimeout(timer));
</script>

<ul class="lines" role="status">
  {#each lines as line, i (i)}
    <li class={line.tone}>
      <span>{t(line.key, line.params)}</span>
      {#if line.copy !== undefined}
        <ActionButton id={actionOf(i)}>
          <Icon name={copied?.line !== i ? 'copy' : copied.ok ? 'check' : 'close'} />
        </ActionButton>
      {/if}
    </li>
  {/each}
</ul>

<style>
  .lines {
    margin: 0 0 6px;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    min-height: 22px;
    font-variant-numeric: tabular-nums;
  }
  li :global(.ib) {
    flex: none;
    width: 22px;
    height: 22px;
  }
  .note {
    color: var(--muted);
  }
  .failed {
    color: var(--bad);
    overflow-wrap: anywhere;
  }
</style>
