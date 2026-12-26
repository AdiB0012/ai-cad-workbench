<script lang="ts">
  // Settings > Printers and calibration, the slicer (F-509): which program
  // opens a part with one click. The core finds Bambu Studio, OrcaSlicer
  // and PrusaSlicer where they install, and keeps the user's pick. For
  // another place the user points at the program in the system's file
  // picker, which the core opens: the window never names a program to
  // start. The first slicer found is in use until the user picks one, and
  // while the picked one cannot be used. The same slicer works out what each
  // part takes to print, unless the user turns that off (F-510).
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { ChosenSlicer, Failure } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { failureMessage, t } from '../lib/i18n/index.svelte';
  import { pickSlicer } from '../lib/project-actions';
  import ActionButton from './ActionButton.svelte';

  const uid = $props.id();

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');

  let busy = $state(false);
  /** Why the last pick or look was refused, until the next one. */
  let refused = $state<Failure | null>(null);

  /** The picked slicer when it has a row of its own: a program the user pointed at, or one that is gone. */
  const alone = $derived(core.slicer.chosen && (core.slicer.chosen.program !== null || core.slicer.chosen.problem) ? core.slicer.chosen : null);
  const works = $derived(alone !== null && alone.problem === null);

  function name(chosen: ChosenSlicer): string {
    return chosen.name || t('slicer.program');
  }

  async function run(command: () => Promise<boolean>): Promise<void> {
    busy = true;
    refused = null;
    core.dismissFailure();
    try {
      // `false` without a failure: the user closed the picker.
      if (!(await command())) refused = core.failure;
    } finally {
      busy = false;
    }
  }

  // Every button is a registered action (NF-20). They need what the section
  // shows, so they live here, as the other settings' do.
  $effect.pre(() => {
    const removes = [
      actions.register({
        id: 'slicer.look',
        label: () => 'slicer.lookAgain',
        title: () => 'slicer.lookAgainTitle',
        palette: false,
        enabled: () => !busy,
        run: () => void run(() => core.lookForSlicers()),
      }),
      actions.register({
        id: 'slicer.pick',
        label: () => 'slicer.pick',
        title: () => 'slicer.pickTitle',
        palette: false,
        enabled: () => !busy,
        run: () => void run(() => pickSlicer(core)),
      }),
      actions.register({
        id: 'slicing.switch',
        label: () => 'slicing.switch',
        title: () => 'slicing.switchTitle',
        palette: false,
        enabled: () => !busy,
        pressed: () => core.slicing.on,
        run: () => void run(() => core.setSlicing(!core.slicing.on)),
      }),
      ...core.slicer.found.map(({ app, name }) =>
        actions.register({
          id: `slicer.use.${app}`,
          label: () => 'slicer.use',
          title: () => 'slicer.useTitle',
          params: () => ({ name }),
          palette: false,
          enabled: () => !busy,
          run: () => void run(() => core.useSlicer(app)),
        }),
      ),
    ];
    return () => removes.forEach((remove) => remove());
  });
</script>

<section aria-labelledby={`${uid}-title`}>
  <div class="head">
    <h4 id={`${uid}-title`}>{t('slicer.title')}</h4>
    <ActionButton id="slicer.look" variant="text" />
    <ActionButton id="slicer.pick" variant="text" tone="secondary" />
  </div>
  <p class="note">{t('slicer.about')}</p>
  {#if refused}
    <p class="bad" role="alert">{failureMessage(refused.code)} {refused.detail}</p>
  {/if}
  {#if !core.slicer.looked}
    <p class="note" role="status">{t('slicer.looking')}</p>
  {:else if core.slicer.found.length === 0 && !alone}
    <p class="note" role="status">{t('slicer.noneFound')}</p>
  {:else}
    <ul class="card" aria-label={t('slicer.title')}>
      {#if alone}
        <li>
          <div class="what">
            <span class="name">
              {name(alone)}
              {#if works}<span class="badge">{t('slicer.inUse')}</span>{/if}
            </span>
            {#if alone.program}<span class="facts">{alone.program}</span>{/if}
            {#if alone.problem}
              <span class="facts no">
                {t(`slicer.problem.${alone.problem}`)}
                {#if core.slicer.in_use}{t('slicer.standsIn', { slicer: core.slicer.in_use })}{/if}
              </span>
            {/if}
          </div>
        </li>
      {/if}
      {#each core.slicer.found as slicer (slicer.app)}
        {@const used = !works && core.slicer.in_use === slicer.name}
        <li>
          <div class="what">
            <span class="name">
              {slicer.name}
              {#if used}<span class="badge">{t('slicer.inUse')}</span>{/if}
            </span>
            <span class="facts">{t('slicer.found')}</span>
          </div>
          {#if !used || alone}<ActionButton id={`slicer.use.${slicer.app}`} variant="text" />{/if}
        </li>
      {/each}
    </ul>
  {/if}
  <p class="note">{t('slicing.onAbout')}</p>
  <div class="switch"><ActionButton id="slicing.switch" variant="text" /></div>
</section>

<style>
  .head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  h4 {
    flex: 1;
    margin: 0;
    font-size: 13px;
  }
  .note {
    margin: 4px 0 8px;
    font-size: 12px;
    color: var(--muted);
  }
  ul {
    margin: 0 0 12px;
    padding: 2px 12px;
    list-style: none;
  }
  li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 8px;
    padding: 7px 0;
  }
  li + li {
    border-top: 1px solid var(--card-line);
  }
  .what {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .name {
    overflow-wrap: anywhere;
  }
  .facts {
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .facts.no {
    color: var(--warn);
  }
  .badge {
    padding: 1px 6px;
    border-radius: 999px;
    font-size: 11px;
    white-space: nowrap;
    color: var(--accent);
    background: var(--accent-soft);
  }
  .switch {
    display: flex;
    width: fit-content;
    margin-bottom: 12px;
    padding: 2px;
    border-radius: 8px;
    background: var(--sunken);
  }
  .switch :global(.tb) {
    color: var(--muted);
  }
  .switch :global(.tb[aria-pressed='true']) {
    color: var(--text);
    background: var(--raised);
    box-shadow: var(--elev-1);
  }
  .bad {
    margin: 0 0 8px;
    font-size: 12px;
    color: var(--bad);
  }
</style>
