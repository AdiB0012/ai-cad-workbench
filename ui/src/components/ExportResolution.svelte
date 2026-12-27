<script lang="ts">
  // How closely the triangles of the project's 3MF and STL files follow the
  // true surfaces (F-702), in the project's settings: the choices with what
  // each promises and what the files of a part come to, and the picture of a
  // screw's hole. A choice first says what it does; its button is one undo
  // step. The core meshes the part for the sizes, so they arrive a moment
  // later.
  import { getContext, tick } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { ExportSize, Resolution } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { failureMessage, t, type MessageKey } from '../lib/i18n/index.svelte';
  import { lockedBy } from '../lib/menu/design-bar';
  import { partName } from '../lib/names.svelte';
  import { mm, sizeable, sizeLines } from '../lib/resolution';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import HoleEdge from './HoleEdge.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');

  const NAMES: Record<Resolution, MessageKey> = {
    fine: 'resolution.fine',
    standard: 'resolution.standard',
    coarse: 'resolution.coarse',
  };

  const view = $derived(core.project?.resolution ?? null);
  const now = $derived(view?.now ?? 'fine');
  /** The choice the user looks at, until they use it or keep the one that holds. */
  let picked = $state<Resolution | null>(null);
  let change = $state<HTMLElement>();
  const shown = $derived(picked ?? now);
  const at = $derived(view?.choices.findIndex((choice) => choice.id === shown) ?? -1);
  const was = $derived(view?.choices.findIndex((choice) => choice.id === now) ?? -1);
  const cut = $derived(view?.hole?.cut[at] ?? null);
  /** What the pick does to round holes, against the choice that holds: only Fine is as the fit coupon. The core lists the finest first. */
  const does = $derived<MessageKey>(
    shown === 'fine' ? 'resolution.change.finest' : at < was ? 'resolution.change.finer' : 'resolution.change.coarser',
  );
  let sending = $state(false);
  const locked = $derived(sending ? 'design.sending' : lockedBy(core));

  // F-702: what the files come to, for the part in view or one the user picks here.
  const parts = $derived(sizeable(core.parts));
  let wanted = $state<string | null>(null);
  const part = $derived(parts.find((p) => p.id === (wanted ?? core.partInView?.id))?.id ?? parts[0]?.id ?? null);
  let sizes = $state.raw<{ part: string; answer: ExportSize[] | { code: string } } | null>(null);
  const known = $derived(sizes?.part === part ? sizes?.answer : undefined);
  const revision = $derived(core.project?.revision);
  $effect(() => {
    const asked = part;
    void revision;
    if (asked === null) return;
    let current = true;
    void core.exportSizes(asked).then((answer) => {
      if (current) sizes = { part: asked, answer };
    });
    return () => {
      current = false;
    };
  });
  const sizeOf = (id: Resolution) => (Array.isArray(known) ? known.find((size) => size.id === id) : undefined);

  const refused = $derived.by(() => {
    const { tool, result } = core.answer ?? {};
    return tool === 'set_export_resolution' && result && !result.ok ? result : null;
  });

  /** Looks at a choice. What it does stands below, so that comes into view. */
  function pick(id: Resolution): void {
    picked = id;
    void tick().then(() => change?.scrollIntoView({ block: 'nearest' }));
  }

  async function use(): Promise<void> {
    const wish = picked;
    if (wish === null || wish === now || locked !== null) return;
    sending = true;
    const result = await core.edit('set_export_resolution', { resolution: wish }, t('edit.resolution', { name: t(NAMES[wish]) }));
    sending = false;
    if (result?.ok) picked = null;
  }

  $effect.pre(() => {
    const removes = [
      actions.register({
        id: 'resolution.use',
        label: () => 'resolution.use',
        params: () => ({ name: t(NAMES[shown]) }),
        palette: false,
        enabled: () => picked !== null && picked !== now && locked === null,
        why: () => locked,
        run: () => void use(),
      }),
      actions.register({
        id: 'resolution.keep',
        label: () => 'resolution.keep',
        params: () => ({ name: t(NAMES[now]) }),
        palette: false,
        run: () => (picked = null),
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });
</script>

{#if view}
  <div class="card" role="group" aria-labelledby="settings-resolution">
    <h4 id="settings-resolution">{t('resolution.title')}</h4>
    <p class="note">{t('resolution.about')}</p>
    <div class="columns">
      <div class="left">
        <div class="choices" role="radiogroup" aria-labelledby="settings-resolution">
          {#each view.choices as { id, max_error_mm } (id)}
            {@const size = sizeOf(id)}
            {@const lines = size && sizeLines(size, t)}
            <label class="option" class:on={shown === id}>
              <input type="radio" name="export-resolution" value={id} checked={shown === id} onchange={() => pick(id)} />
              <span class="what">
                <span class="name">{t(NAMES[id])}{#if id === now}<span class="badge">{t('resolution.inUse')}</span>{/if}</span>
                <span class="detail">{t('resolution.within', { mm: mm(size?.max_error_mm ?? max_error_mm) })}</span>
                {#if lines}<span class="detail">{lines.triangles}</span><span class="detail">{lines.files}</span>{/if}
              </span>
            </label>
          {/each}
        </div>
        {#if part === null}
          <p class="note">{t('resolution.noPart')}</p>
        {:else}
          <div class="of">
            <label for="resolution-part">{t('resolution.sizesOf')}</label>
            <select id="resolution-part" value={part} onchange={(event) => (wanted = event.currentTarget.value)}>
              {#each parts as p (p.id)}<option value={p.id}>{partName(p.id)}</option>{/each}
            </select>
          </div>
          <p class="note" role="status">
            {#if known === undefined}{t('resolution.working')}{:else if !Array.isArray(known)}{failureMessage(known.code)}{/if}
          </p>
        {/if}
      </div>
      {#if view.hole && cut}<HoleEdge hole={view.hole} {cut} />{/if}
    </div>
    {#if shown !== now}
      <div class="change" data-testid="resolution-change" bind:this={change}>
        <strong>{t('resolution.change.title', { name: t(NAMES[shown]) })}</strong>
        <ul>
          {#if view.hole && cut}
            {@const says = { screw: view.hole.screw, admits: mm(cut.admits_mm), before: mm(view.hole.cut[was]?.admits_mm ?? cut.admits_mm) }}
            <li>{t('resolution.change.hole', says)}</li>
          {/if}
          <li>{t(does)}</li>
          <li>{t('resolution.change.files')}</li>
        </ul>
        {#if locked}<p class="note">{t(locked)}</p>{/if}
        <div class="buttons">
          <ActionButton id="resolution.keep" variant="text" tone="secondary" />
          <ActionButton id="resolution.use" variant="text" tone="primary" />
        </div>
      </div>
    {/if}
    {#if refused}<EditResultLine result={refused} />{/if}
    <p class="note">{t('resolution.exact')}</p>
  </div>
{/if}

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
  .note:empty {
    display: none;
  }
  .columns {
    display: flex;
    flex-wrap: wrap;
    gap: 14px;
  }
  .left {
    flex: 1 1 200px;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .choices {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .option {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: 7px;
    background: var(--well);
    cursor: pointer;
  }
  .option.on {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .option input {
    margin: 2px 0 0;
    accent-color: var(--accent);
  }
  .option:has(input:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .option input:focus-visible {
    outline: none;
  }
  .what {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .name {
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: 500;
  }
  .badge {
    padding: 1px 6px;
    border-radius: 999px;
    font-size: 11px;
    color: var(--accent);
    background: var(--card);
  }
  .detail {
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    color: var(--muted);
  }
  .of {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
  }
  .of label {
    flex: none;
    color: var(--muted);
  }
  .of select {
    flex: 1;
    min-width: 0;
    font: inherit;
    color: var(--text);
    padding: 3px 6px;
    background: var(--card);
    border: 1px solid var(--input-border);
    border-radius: 6px;
  }
  .change {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 12px;
    border: 1px solid var(--warn);
    border-radius: 8px;
    background: var(--warn-soft);
  }
  .change ul {
    margin: 0;
    padding-left: 18px;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
