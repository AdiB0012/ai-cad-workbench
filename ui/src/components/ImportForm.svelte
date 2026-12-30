<script lang="ts">
  // The form for a model the user picked (F-700, F-704, F-709,
  // F-103; docs/architecture.md, "Files brought in"): the part it goes into,
  // how large it is and where it stands, and where it comes from. It becomes
  // a reference in the part, to design around: in no volume, no check and no
  // export. The view shows it as a ghost while the user fills the form in.
  import { getContext, onMount, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { PickedFile } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { partName, readable } from '../lib/names.svelte';
  import { optionName } from '../lib/menu/actions';
  import { Draft } from '../lib/menu/draft.svelte';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import { targetIn } from '../lib/menu/forms';
  import { hasNoUnit, importCalls, scaleHint, scaleIsShared, startImport, UNIT_NAMES, UPS, type ImportTarget, type ImportValues, type Unit, type Up } from '../lib/menu/imports';
  import { BASE_PLANES, newPart } from '../lib/menu/shapes';
  import { sizeText } from '../lib/references';
  import { selectionLabel } from '../lib/selection-label';
  import ActionButton from './ActionButton.svelte';
  import OriginFields from './OriginFields.svelte';
  import ToolAnswer from './ToolAnswer.svelte';
  import ToolField from './ToolField.svelte';
  import ToolPanel from './ToolPanel.svelte';

  let { picked }: { picked: PickedFile } = $props();

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');

  /** Where it goes: a part, by its id, or `''` for a new one. */
  let into = $state(untrack(() => core.partInView?.id ?? ''));
  let typed = $state.raw<Partial<ImportValues>>({});
  let frame = $state<HTMLElement>();
  let foot = $state(0);

  const part = $derived(core.parts.find((p) => p.id === into) ?? null);
  const picks = $derived(part ? targetIn(part, core.selectedRefs, core.meshes) : null);
  const target = $derived.by((): ImportTarget => {
    if (part) return { part: part.id, made: null, face: picks && menu.flatFace(picks) };
    // The file's own name stays off the part: a part's name reaches the assistant (NF-12).
    const made = newPart(t('import.newPartName'), core.parts);
    return { part: made.part, made: { tool: 'create_part', input: made }, face: null };
  });
  /** Whether another scale moves more than this file. Then one typed here before counts no longer. */
  const shared = $derived(scaleIsShared(core.imports, core.parts));
  const own = $derived.by((): Partial<ImportValues> => {
    const { one_to, ...rest } = typed;
    return shared || one_to === undefined ? rest : typed;
  });
  const values = $derived(startImport(own, target, part?.features ?? [], core.imports, picked.file, t('import.reason')));
  const calls = $derived(importCalls(values, picked, target, core.imports, core.parameters.map((p) => p.name)));
  const draft = new Draft(core, menu, () => calls);

  /** How large it is on the model, as the core measured it. */
  const size = $derived.by(() => {
    const box = draft.shown?.result?.ok ? (draft.shown.result.measure.bbox_mm as { size?: unknown } | undefined)?.size : null;
    return Array.isArray(box) ? sizeText(box.map(Number)) : null;
  });

  // A face picked in the view is where the file goes, and its part the one it goes into.
  let seen = untrack(() => JSON.stringify(core.selectedRefs));
  $effect.pre(() => {
    const now = JSON.stringify(core.selectedRefs);
    untrack(() => {
      if (now === seen) return;
      seen = now;
      const parts = [...new Set(core.selectedRefs.map((s) => s.part))];
      if (parts.length !== 1) return;
      goTo(parts[0]!);
      if (target.face !== null) forget('on');
    });
  });

  function set(change: Partial<ImportValues>): void {
    typed = { ...typed, ...change };
  }

  /** Lets `field` hold again what the form starts with. */
  function forget(field: keyof ImportValues): void {
    typed = Object.fromEntries(Object.entries(typed).filter(([name]) => name !== field));
  }

  function goTo(id: string): void {
    if (id === into) return;
    // The plane was the other part's.
    forget('on');
    into = id;
  }

  function cancel(): void {
    if (!menu.sending) menu.bar = null;
  }

  async function apply(): Promise<void> {
    const [at, id] = [target.part, values.id.trim()];
    if (!(await draft.send(t('edit.add', { feature: `${into === '' ? t('import.newPartName') : partName(at)} · ${readable(id)}` })))) return;
    core.select(at, id);
    menu.bar = null;
  }

  $effect.pre(() => {
    const removes = [
      actions.register({ id: 'design.import.apply', label: () => 'form.add', palette: false, enabled: () => draft.ready, run: () => void apply() }),
      actions.register({ id: 'design.import.cancel', label: () => 'form.cancel', palette: false, enabled: () => !menu.sending, run: cancel }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  onMount(() => frame?.querySelector<HTMLElement>('select, input')?.focus());

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.isComposing && event.target instanceof HTMLInputElement) {
      event.preventDefault();
      actions.run('design.import.apply');
    }
  }
</script>

{#snippet text(id: string, value: string, change: (text: string) => void, label: string | undefined = undefined)}
  <input
    {id}
    type="text"
    inputmode="decimal"
    spellcheck="false"
    autocomplete="off"
    title={t('form.quantityTitle')}
    aria-label={label}
    {value}
    oninput={(event) => change(event.currentTarget.value)}
  />
{/snippet}

<ToolPanel title={t('import.modelTitle')} oncancel={cancel}>
  <div class="file">
    <strong>{picked.name}</strong>
    {#if picked.model}<span>{t('import.holds', { faces: picked.model.faces })}</span>{/if}
    <ActionButton id="import.pick" variant="text" tone="secondary" />
  </div>
  <!-- Enter in a field sends the form, as its button does. -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="fields" bind:this={frame} style:--foot="{foot}px" {onkeydown}>
    <ToolField name={t('design.part')} control="import-part">
      <select id="import-part" value={into} onchange={(event) => goTo(event.currentTarget.value)}>
        {#each core.parts as { id } (id)}<option value={id}>{partName(id)}</option>{/each}
        <option value="">{t('import.newPart')}</option>
      </select>
    </ToolField>
    {#if hasNoUnit(picked.file)}
      <ToolField name={t('import.unit')} control="import-unit" hint={t('import.unitHint')}>
        <select id="import-unit" value={values.unit} onchange={(event) => set({ unit: event.currentTarget.value as Unit })}>
          {#each UNIT_NAMES as unit (unit)}<option value={unit}>{t(`import.unit.${unit}`)}</option>{/each}
        </select>
      </ToolField>
    {/if}
    <ToolField name={t('import.size')} control="import-size" hint={size ? t('import.sizeNow', { size }) : ''} now>
      <select id="import-size" value={values.full_size ? 'real' : 'file'} onchange={(event) => set({ full_size: event.currentTarget.value === 'real' })}>
        <option value="file">{t('import.size.file')}</option>
        <option value="real">{t('import.size.real')}</option>
      </select>
    </ToolField>
    {#if values.full_size}
      <ToolField name={t('import.scale')} control="import-scale" hint={shared ? t('import.scaleShared') : scaleHint(values.one_to)}>
        <span class="lead">1 :</span>
        {#if shared}<span class="num">{values.one_to}</span>{:else}{@render text('import-scale', values.one_to, (text) => set({ one_to: text }))}{/if}
      </ToolField>
    {/if}
    <ToolField
      name={t('shape.on')}
      control="import-on"
      now
      hint={values.on !== 'face' ? '' : target.face ? selectionLabel({ part: target.part, kind: 'face', reference: target.face }) : t(picks?.references.length ? 'shape.notFlat' : 'form.pickFace')}
    >
      <select id="import-on" value={values.on} onchange={(event) => set({ on: event.currentTarget.value as ImportValues['on'] })}>
        {#if picks && picks.body !== null}<option value="face">{t('form.aFace')}</option>{/if}
        {#each BASE_PLANES as plane (plane)}<option value={plane}>{optionName(plane)}</option>{/each}
      </select>
    </ToolField>
    {#if values.on !== 'face'}
      <ToolField name={t('field.plane.offset_mm')} control="import-offset" optional unit="mm">{@render text('import-offset', values.offset_mm, (text) => set({ offset_mm: text }))}</ToolField>
    {/if}
    <ToolField name={t('import.up')} control="import-up">
      <select id="import-up" value={values.up} onchange={(event) => set({ up: event.currentTarget.value as Up })}>
        {#each UPS as up (up)}<option value={up}>{t('import.upAxis', { axis: up })}</option>{/each}
      </select>
    </ToolField>
    <ToolField name={t('import.origin')} control="import-origin">
      <select id="import-origin" value={values.origin} onchange={(event) => set({ origin: event.currentTarget.value as ImportValues['origin'] })}>
        <option value="base">{t('import.origin.base')}</option>
        <option value="file">{t('import.origin.file')}</option>
      </select>
    </ToolField>
    <ToolField name={t('import.at')} unit="mm" hint={values.on === 'face' ? t('form.positionHint') : ''}>
      {#each ['X', 'Y'] as axis, i (axis)}
        {@render text(`import-at-${axis}`, values.at_mm[i]!, (text) => set({ at_mm: i === 0 ? [text, values.at_mm[1]] : [values.at_mm[0], text] }), t('form.axis', { field: t('import.at'), axis }))}
      {/each}
    </ToolField>
    <ToolField name={t('import.turn')} control="import-turn" optional unit="°">{@render text('import-turn', values.turn_deg, (text) => set({ turn_deg: text }))}</ToolField>
    <div class="group">
      {#each [['id', values.id], ['intent', values.intent]] as const as [field, value] (field)}
        <ToolField name={t(`field.${field}`)} control={`import-${field}`}>
          <input id={`import-${field}`} type="text" spellcheck={field === 'intent'} autocomplete="off" {value} oninput={(event) => set({ [field]: event.currentTarget.value })} />
        </ToolField>
      {/each}
    </div>
    <div class="group"><OriginFields id="import" file={picked.file} origin={values} onchange={set} /></div>
  </div>
  <ToolAnswer {draft} bind:height={foot} />
</ToolPanel>

<style>
  .file {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px 10px;
    font-size: 12px;
    color: var(--muted);
  }
  .file strong {
    flex-basis: 100%;
    color: var(--text);
    overflow-wrap: anywhere;
  }
  .file :global(.btn) {
    margin-left: auto;
  }
  .fields,
  .group {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .group {
    padding-top: 8px;
    border-top: 1px solid var(--divider);
  }
  .lead {
    white-space: nowrap;
    color: var(--muted);
  }
</style>
