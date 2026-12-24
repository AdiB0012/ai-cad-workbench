<script lang="ts">
  // The problem report before it is saved (NF-16): the user reads every text
  // of it, decides whether the project comes along, and saves it as one zip
  // file. The core made the texts, takes out what is private (NF-13) and
  // saves exactly what shows here; nothing is sent. The texts hold names and
  // words from outside, so they show as text, never as HTML (F-810).
  import { getContext, onMount } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { Failure, ReportView, SavedReport } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { reportTab, windowInfo } from '../lib/problem-report';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import Modal from './Modal.svelte';
  import Notice from './Notice.svelte';
  import Working from './Working.svelte';

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  let report = $state.raw<ReportView | null>(null);
  let failure = $state.raw<Failure | null>(null);
  /** The text that shows, by its place in the report. */
  let shown = $state(0);
  let withProject = $state(false);
  let saving = $state(false);
  let saved = $state.raw<SavedReport | null>(null);
  let gone = false;

  const files = $derived(report?.files ?? []);
  const kilobytes = (bytes: number) => String(Math.max(1, Math.round(bytes / 1000)));

  onMount(() => {
    void core.problemReport(windowInfo()).then((answer) => {
      if ('code' in answer) failure = answer;
      else report = answer;
    });
    return () => (gone = true);
  });

  /** A save under way waits for the system's own dialog, so this one stays. */
  function close(): void {
    if (!saving) view.problem = false;
  }

  async function save(): Promise<void> {
    saving = true;
    failure = null;
    saved = null;
    const answer = await core.saveProblemReport(t('problem.saveTitle'), t('problem.filter'), withProject);
    saving = false;
    if (answer === null || gone) return;
    if ('code' in answer) {
      failure = answer;
      return;
    }
    saved = answer;
    // The crash is in the file now, so its note has done its work.
    if (core.lastRun) void core.dismissLastRun();
  }

  $effect.pre(() => {
    const removes = [
      ...files.map((file, index) =>
        actions.register({
          id: `problem.file.${index}`,
          label: () => reportTab(file.name),
          params: () => ({ name: file.name }),
          palette: false,
          pressed: () => shown === index,
          run: () => (shown = index),
        }),
      ),
      actions.register({
        id: 'problem.save',
        label: () => 'problem.save',
        title: () => 'problem.saveTitle',
        palette: false,
        enabled: () => report !== null && !saving,
        run: () => void save(),
      }),
      actions.register({
        id: 'problem.show',
        label: () => 'problem.show',
        palette: false,
        run: () => void core.showProblemReport().then((why) => (failure = why)),
      }),
      actions.register({
        id: 'problem.close',
        label: () => (saved ? 'problem.close' : 'form.cancel'),
        palette: false,
        enabled: () => !saving,
        run: close,
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });
</script>

<Modal labelledby="problem-title" onclose={close} class="problem">
  <div class="frame">
    <h2 id="problem-title">{t('problem.title')}</h2>
    <p>{t('problem.about')}</p>
    <p>{t('problem.read')}</p>
    {#if report}
      <div class="report">
        <div class="tabs" role="tablist" aria-label={t('problem.files')}>
          {#each files as file, index (file.name)}
            <ActionButton id={`problem.file.${index}`} variant="text" role="tab" />
          {/each}
        </div>
        {#each files as file, index (file.name)}
          {#if shown === index}
            <div class="text" role="tabpanel" tabindex="0" aria-label={t(reportTab(file.name), { name: file.name })}>
              <pre>{file.text}</pre>
            </div>
          {/if}
        {/each}
      </div>
      {#if !report.keys_checked}<p class="warn" role="status">{t('problem.keysUnchecked')}</p>{/if}
      {#if report.project}
        {@const project = report.project}
        <div class="project">
          <label>
            <input type="checkbox" bind:checked={withProject} disabled={saving} onchange={() => (saved = null)} />
            {t('problem.withProject', { name: project.name })}
          </label>
          <p class="note">
            {t('problem.projectAbout', { count: project.files.length, size: kilobytes(project.bytes) })}
          </p>
          {#if withProject}
            <ul aria-label={t('problem.projectFiles')}>
              {#each project.files as file (file)}<li>{file}</li>{/each}
            </ul>
            {#if project.left_out.length > 0}
              <p class="note">{t('problem.leftOut', { files: project.left_out.join(', ') })}</p>
            {/if}
          {/if}
        </div>
      {/if}
    {:else if !failure}
      <p class="note" role="status">{t('problem.preparing')}</p>
    {/if}
    {#if failure}<Notice {failure} dismiss={false} report={false} />{/if}
    <div class="choices">
      <Working busy={saving} />
      {#if saved}
        <span class="saved" role="status">{t('problem.saved', { size: kilobytes(saved.bytes) })}</span>
        <ActionButton id="problem.show" variant="text" />
      {/if}
      <ActionButton id="problem.close" variant="text" tone="secondary" />
      <ActionButton id="problem.save" variant="text" tone={saved ? 'secondary' : 'primary'} />
    </div>
  </div>
</Modal>

<style>
  :global(.modal.problem) {
    width: min(720px, calc(100vw - 32px));
    max-height: calc(100vh - 48px);
  }
  .frame {
    padding: 18px 20px 16px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }
  p {
    margin: 0;
  }
  .note {
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .warn {
    color: var(--warn);
  }
  .report {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  /* As the bottom panel's tabs. */
  .tabs {
    align-self: flex-start;
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
    padding: 2px;
    background: var(--sunken);
    border-radius: 8px;
  }
  .tabs :global(.tb) {
    padding: 4px 10px;
    font-weight: 500;
    color: var(--muted);
  }
  .tabs :global(.tb[aria-selected='true']) {
    background: var(--raised);
    box-shadow: var(--elev-1);
    color: var(--text);
  }
  /* The height stays while the user goes through the texts. */
  .text {
    height: min(280px, 38vh);
    overflow: auto;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--well);
  }
  pre {
    margin: 0;
    font-family: var(--mono, monospace);
    font-size: 11.5px;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
  }
  .project {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  label {
    display: flex;
    align-items: center;
    gap: 8px;
    overflow-wrap: anywhere;
  }
  label input {
    margin: 0;
    flex: none;
  }
  .project .note {
    padding-left: 21px;
  }
  ul {
    margin: 0 0 0 21px;
    padding: 6px 10px;
    max-height: 96px;
    overflow: auto;
    list-style: none;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--well);
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  .choices {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 4px;
  }
  .saved {
    margin-right: auto;
  }
  .choices :global(.btn) {
    min-height: 34px;
    padding: 6px 14px;
  }
</style>
