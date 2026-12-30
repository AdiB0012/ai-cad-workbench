<script lang="ts">
  // The next step of the part in view, in the bottom panel's bar, as the
  // mockup draws it: "Next step: pass the print checks, blocked by
  // Overhang 62°" (F-906). The core derives the step and its blockers with
  // the lifecycle (AD-14). Each blocker links to its cause (lib/go-to-blocker.ts).
  //
  // While the step is to export the part or to print it, and nothing blocks
  // it, the bar offers the button that does it: the part opens in the
  // user's slicer (F-509), and with it all of the plate that shows (F-511).
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { CoreState } from '../lib/core-state.svelte';
  import { goToBlocker } from '../lib/go-to-blocker';
  import { t } from '../lib/i18n/index.svelte';
  import { lockedBy } from '../lib/menu/design-bar';
  import { partName } from '../lib/names.svelte';
  import { blockerEntries, entryText, stepText, type BlockerEntry } from '../lib/next-step';
  import { partShown, plateShown } from '../lib/print-prep';
  import { openInSlicerText } from '../lib/project-actions';
  import { instead } from '../lib/references';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  /** The part the bar speaks of; a file to design around has no next step (F-704). */
  const part = $derived.by(() => {
    const shown = partShown(core, view);
    return shown && instead(shown) === null ? shown : null;
  });
  /** The build plate it lies on, while Print prep shows that. */
  const plate = $derived(plateShown(core, view));
  const entries = $derived(part ? blockerEntries(part.lifecycle.next.blockers) : []);
  const results = $derived(core.checks.find((c) => c.part === part?.id)?.results ?? []);

  const forSlicer = $derived(
    entries.length === 0 && (part?.lifecycle.next.step === 'print_ready' || part?.lifecycle.next.step === 'printed'),
  );

  /** The action a click on `entry` of `part` runs, or `null` for one with nowhere to go. */
  function actionId(part: string, entry: BlockerEntry): string | null {
    switch (entry.kind) {
      case 'fixes':
        return `next.fixes.${part}`;
      case 'target':
        return `next.target.${part}`;
      case 'finding':
        return `next.finding.${part}.${entry.check}`;
      case 'checks':
        return `next.checks.${part}`;
      case 'stopped':
        return `next.stopped.${part}`;
      case 'print':
        return `next.print.${part}.${entry.print}`;
      case 'piece':
        return `next.piece.${entry.part}`;
      case 'building':
        return null;
    }
  }

  // Each blocker is an action, so the palette lists it (NF-20). They are
  // registered before the bar draws its buttons, which look them up.
  $effect.pre(() => {
    const id = part?.id;
    if (id === undefined) return;
    const removes = entries.map((entry) => {
      const action = actionId(id, entry);
      if (action === null) return () => {};
      const run = () => goToBlocker({ actions, core, view }, id, entry);
      switch (entry.kind) {
        case 'fixes':
          return actions.register({
            id: action,
            label: () => 'fix.searchTitle',
            params: () => ({ part: partName(id) }),
            // While a change waits as a preview, the search has no model of its own.
            enabled: () => lockedBy(core) === null,
            why: () => lockedBy(core),
            run,
          });
        case 'target':
          return actions.register({
            id: action,
            label: () => 'target.chooseOf',
            params: () => ({ part: partName(id) }),
            run,
          });
        case 'finding':
          return actions.register({
            id: action,
            label: () => 'next.findingTitle',
            params: () => ({ part: partName(id), finding: entryText(entry, core.checks.find((c) => c.part === id)?.results ?? [], t) }),
            run,
          });
        case 'checks':
        case 'stopped':
          return actions.register({
            id: action,
            label: () => 'next.checksTitle',
            params: () => ({ part: partName(id) }),
            run,
          });
        case 'print':
          return actions.register({
            id: action,
            label: () => (entry.failed ? 'next.printFailedTitle' : 'next.fitTitle'),
            params: () => ({ part: partName(id) }),
            run,
          });
        case 'piece':
          return actions.register({
            id: action,
            label: () => 'next.pieceTitle',
            params: () => ({ part: partName(id), piece: partName(entry.part) }),
            run,
          });
        case 'building':
          return () => {};
      }
    });
    return () => removes.forEach((remove) => remove());
  });
</script>

{#if part}
  <!-- Inline words with real spaces, so the bar reads as one sentence, also to a screen reader. -->
  <p class="next" data-next-step={part.lifecycle.next.step ?? 'none'}>
    {t('next.label')}
    <span class="step">{plate && part.lifecycle.next.step === 'print_ready' ? t('next.step.itsPlate') : stepText(part.lifecycle.next, t)}</span
    >{#if entries.length > 0}{`, ${t('next.blockedBy')} `}{#each entries as entry, i (i)}{@const id = actionId(part.id, entry)}{#if i > 0}{', '}{/if}{#if id}<span
            class="blocker"
            data-blocker={entry.kind}><ActionButton {id} variant="text">{entryText(entry, results, t)}</ActionButton></span
          >{:else}<span class="blocker waits" data-blocker={entry.kind}>{entryText(entry, results, t)}</span>{/if}{/each}{/if}
  </p>
  {#if forSlicer}
    <span class="does"
      ><ActionButton id={plate ? `plate.open.${plate.number}` : `slicer.open.${part.id}`} variant="text" tone="secondary">{openInSlicerText(core)}</ActionButton></span
    >
  {/if}
{/if}

<style>
  .next {
    margin: 0;
    min-width: 0;
    color: var(--muted);
  }
  .step,
  .waits {
    color: var(--text);
  }
  /* Each blocker reads as a link: plain text in the accent colour. */
  .blocker :global(.tb) {
    display: inline;
    padding: 1px 3px;
    margin: 0 -3px;
    color: var(--accent);
    font-weight: 500;
  }
  /* The step's own button: small, so the bar keeps its height. */
  .does {
    flex: none;
  }
  .does :global(.tb) {
    min-height: 22px;
    padding: 1px 8px;
  }
</style>
