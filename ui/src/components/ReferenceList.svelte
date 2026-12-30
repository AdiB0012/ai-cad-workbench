<script lang="ts">
  // The files the user brought into the project (F-700, F-704, F-709,
  // F-103), in the project panel: a STEP or STL file with the parts it
  // stands in and the way to a body of one's own over it, an image with the
  // blueprints laid from it. Each says where it
  // comes from and whether its license lets the user pass it on. A file goes
  // from the list with the last thing that uses it. Names, sources and
  // licenses are text from outside, and show as text (F-810).
  import { getContext, tick, untrack } from 'svelte';
  import type { ReferenceFile } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { lockedBy } from '../lib/menu/design-bar';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import { asText, keepCall, originOf, type Origin } from '../lib/menu/imports';
  import { isTraceable, tracesOf } from '../lib/menu/trace';
  import { fullName, partName, readable } from '../lib/names.svelte';
  import { importsOf, originText } from '../lib/references';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import Icon from './Icon.svelte';
  import OriginFields from './OriginFields.svelte';
  import TreeSection from './TreeSection.svelte';

  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');
  const view = getContext<View>('view');

  const { files, blueprints, traces, one_to } = $derived(core.imports);
  /** The parts with the lines a body needs, which no body follows yet. */
  const ready = $derived([...new Set(traces.map(({ part }) => part))].filter((part) => isTraceable(tracesOf(traces, part).filter(({ followed }) => !followed))));
  /** Whether anything in the project is as large as the real thing, so its scale means something. */
  const scaled = $derived(one_to !== 1 || blueprints.some((b) => b.blueprint.full_size) || core.parts.some((p) => p.features.some((f) => f.inputs.full_size === true)));

  /** The open form for what is known of a file, which its action opens. */
  let form = $state.raw<{ file: string; origin: Origin } | null>(null);
  $effect.pre(() => {
    const file = view.describing;
    const known = files.find((f) => f.file === file);
    untrack(() => {
      if (form?.file === known?.file) return;
      const was = form?.file;
      form = known ? { file: known.file, origin: originOf(known) } : null;
      if (form) void tick().then(() => rows?.querySelector<HTMLElement>('form input')?.focus());
      else if (was) void focus(`reference.edit.${was}`);
    });
  });
  let rows = $state<HTMLElement>();
  /** The core's refusal of the last call of `tool` from here. */
  const refusalOf = (tool: string) => (core.answer?.tool === tool && !core.answer.result.ok ? core.answer.result : null);
  const why = () => lockedBy(core) ?? (menu.sending ? 'design.sending' : null);

  async function focus(action: string): Promise<void> {
    await tick();
    rows?.querySelector<HTMLElement>(`[data-action="${CSS.escape(action)}"]`)?.focus();
  }

  function close(): void {
    view.describing = null;
  }

  async function save(event: SubmitEvent, known: ReferenceFile): Promise<void> {
    event.preventDefault();
    if (form === null || why() !== null) return;
    const call = keepCall(known, form.origin, known);
    if (call !== null) {
      // The step keeps no name of a file: the assistant may read the history (NF-12).
      const result = await core.edit(call.tool, call.input, t('edit.reference'));
      if (!result?.ok) return;
    }
    close();
  }
</script>

{#snippet refusal(tool: string)}
  {@const result = refusalOf(tool)}
  {#if result}<EditResultLine {result} />{/if}
{/snippet}

{#if files.length > 0}
  <TreeSection section="imports" count={files.length}>
    <div class="rows" bind:this={rows}>
      {#if scaled}
        <div class="scale">
          <span>{t('reference.scale')}</span>
          <span class="to num">{t('scale.to', { one_to: asText(one_to) })}</span>
          <ActionButton id="layout.scale" variant="text">{t('scale.change')}</ActionButton>
        </div>
      {/if}
      <ul aria-label={t('imports.title')}>
        {#each files as known (known.file)}
          {@const sheets = blueprints.filter((b) => b.blueprint.file === known.file)}
          <li data-file={known.name}>
            <div class="line">
              <span class="name">{known.name}</span>
              <ActionButton id={`reference.edit.${known.file}`}><Icon name="edit" size={12} /></ActionButton>
            </div>
            {#if form?.file === known.file}
              <!-- Escape puts the form away, wherever in it the focus is. -->
              <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
              <form
                onsubmit={(event) => save(event, known)}
                aria-label={t('reference.edit', { file: known.name })}
                onkeydown={(event) => {
                  if (event.key !== 'Escape' || event.isComposing) return;
                  event.stopPropagation();
                  close();
                }}
              >
                <OriginFields id="reference" file={known.file} origin={form.origin} onchange={(change) => form && (form = { ...form, origin: { ...form.origin, ...change } })} />
                {@render refusal('keep_reference')}
                <div class="buttons">
                  <button type="submit" class="tb btn primary" disabled={why() !== null}>{t('form.apply')}</button>
                  <button type="button" class="tb btn" onclick={close}>{t('form.cancel')}</button>
                </div>
              </form>
            {:else}
              <p class="note">{originText(known)}</p>
              <p class="note" class:kept={!known.may_share}>{t(known.may_share ? 'reference.shared' : 'reference.kept')}</p>
            {/if}
            {#if known.missing}
              <div class="missing">
                <p>{t('reference.missing')}</p>
                <ActionButton id="design.import" variant="text" tone="secondary">{t('reference.again')}</ActionButton>
              </div>
            {/if}
            {#if known.parts.length > 0}<p class="note">{t('reference.in', { parts: known.parts.map(partName).join(', ') })}</p>{/if}
            {#each known.parts as part (part)}
              {#each importsOf(core, part).filter(({ inputs }) => inputs.file === known.file) as { id } (id)}
                <ActionButton id={`reference.body.${part}.${id}`} variant="text" tone="secondary" />
              {/each}
            {/each}
            {#each sheets as { id, blueprint } (id)}
              <div class="line sheet" class:hidden={view.hiddenSheets.has(id)} data-blueprint={id}>
                <ActionButton id={`blueprint.eye.${id}`}><Icon name={view.hiddenSheets.has(id) ? 'eyeOff' : 'eye'} size={14} /></ActionButton>
                <span class="name">{readable(id)}</span>
                {#if blueprint.locked}<span class="lock" title={t('blueprint.isLocked')}><Icon name="lock" size={12} /></span>{/if}
                <ActionButton id={`blueprint.edit.${id}`}><Icon name="edit" size={12} /></ActionButton>
                <ActionButton id={`blueprint.remove.${id}`}><Icon name="remove" size={12} /></ActionButton>
              </div>
              {@const drawn = traces.filter((line) => line.blueprint === id)}
              {#if drawn.length > 0}
                <ul class="traces" aria-label={t('trace.on', { name: readable(id) })}>
                  {#each drawn as line (`${line.part}.${line.feature}`)}
                    <li class="line">
                      <span class="name">{fullName(line.part, line.feature)}</span>
                      <ActionButton id={`trace.redraw.${line.part}.${line.feature}`}><Icon name="edit" size={12} /></ActionButton>
                    </li>
                  {/each}
                </ul>
              {/if}
              <ActionButton id={`trace.line.${id}`} variant="text" tone="secondary" />
            {/each}
          </li>
        {/each}
      </ul>
      {#each ready as part (part)}
        <div class="ready"><ActionButton id={`trace.body.${part}`} variant="text" tone="secondary" /></div>
      {/each}
    </div>
  </TreeSection>
{/if}

<style>
  .rows {
    padding: 4px 8px 0 22px;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: 35vh;
    overflow-y: auto;
  }
  li {
    padding: 4px 0;
  }
  li + li {
    border-top: 1px solid var(--divider);
  }
  .line {
    display: flex;
    align-items: center;
    gap: 4px;
    min-height: 22px;
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .line :global(.ib) {
    width: 20px;
    height: 20px;
  }
  .sheet {
    margin-left: -4px;
  }
  .traces {
    max-height: none;
    padding-left: 18px;
    font-size: 12px;
    color: var(--muted);
  }
  .traces li {
    padding: 0;
    border: 0;
  }
  .ready {
    padding-top: 6px;
  }
  .sheet.hidden .name,
  .lock {
    color: var(--muted);
  }
  .lock {
    display: flex;
  }
  .note,
  .missing p {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .note.kept {
    color: var(--text);
  }
  .missing {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
    margin: 4px 0;
    padding: 6px 8px;
    border-radius: 6px;
    background: var(--warn-soft);
  }
  .scale {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-bottom: 4px;
    font-size: 12px;
    color: var(--muted);
  }
  .scale .to {
    margin-left: auto;
    white-space: nowrap;
  }
  .scale :global(.tb) {
    color: var(--accent);
  }
  form {
    --label: 64px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin: 4px 0;
    padding: 8px;
    border: 1px solid var(--card-line);
    border-radius: 7px;
    background: var(--card);
  }
  .buttons {
    display: flex;
    gap: 6px;
  }
</style>
