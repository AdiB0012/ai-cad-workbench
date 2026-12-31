<script lang="ts">
  // Settings > Materials (F-502): the built-in materials, the user's edits
  // of them and the materials the user added. Each group of values says
  // where it comes from: the maker's datasheet, or the user. The window
  // sends the values; the core decides which still cite a source and keeps
  // the user's materials in the library database. A material the user adds
  // starts as a copy of the one shown. Restoring the built-in values and
  // deleting an added material ask first. What a kilogram costs is the
  // user's own and no value of the material (F-510): the app's settings keep
  // it, and the same button saves it.
  import { getContext, tick } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { Failure, MaterialValues, MaterialView, Source } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { failureMessage, t, type MessageKey } from '../lib/i18n/index.svelte';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');

  /** The fields of the form, one per value the user can set. */
  type Field =
    | 'name'
    | 'based_on'
    | 'density'
    | 'tensile_xy'
    | 'tensile_z'
    | 'strength_condition'
    | 'hdt'
    | 'load'
    | 'heat_condition'
    | 'shrink_min'
    | 'shrink_max'
    | 'perimeters'
    | 'price'
    | 'currency';

  /** The currencies on offer for the prices, as ISO 4217 codes. */
  const CURRENCIES = ['EUR', 'USD', 'GBP', 'CHF', 'AUD', 'BRL', 'CAD', 'CNY', 'CZK', 'DKK', 'HUF', 'INR', 'JPY', 'NOK', 'PLN', 'RON', 'SEK'];
  /** The most a kilogram costs: the core refuses more. */
  const MAX_PRICE = 1_000_000;

  /** The loads of ISO 75 a heat limit is measured under, in MPa. */
  const LOADS = ['0.45', '1.8'] as const;
  const LOAD_LABELS: Record<(typeof LOADS)[number], MessageKey> = {
    '0.45': 'materials.load.b',
    '1.8': 'materials.load.a',
  };
  const ORIGINS: Record<MaterialView['origin'], MessageKey> = {
    built_in: 'materials.origin.builtIn',
    edited: 'materials.origin.edited',
    added: 'materials.origin.added',
  };

  /** The material the user picked, or whose price was asked for; the first one until then. */
  let picked = $state<string | null>(view.priceOf);
  const shown = $derived(
    core.materials.materials.find((m) => m.id === picked) ?? core.materials.materials[0] ?? null,
  );
  /** What the user typed into each field, until it is saved. */
  let typed = $state<Partial<Record<Field, string>>>({});
  /** Whether the user marked the heat limit and the shrinkage as known, until it is saved. */
  let heatKnown = $state<boolean | undefined>(undefined);
  let shrinkKnown = $state<boolean | undefined>(undefined);
  let busy = $state(false);
  /** Why the core refused the last command, until the next one works. */
  let refused = $state<Failure | null>(null);
  /** The step that waits for the user's OK: restoring the built-in values, or deleting. */
  let asking = $state<'restore' | 'delete' | null>(null);
  /** The list of materials, which scrolls by itself once it is longer than the dialog. */
  let list: HTMLUListElement | undefined = $state();

  function pick(id: string): void {
    if (id === shown?.id) return;
    picked = id;
    typed = {};
    heatKnown = undefined;
    shrinkKnown = undefined;
    refused = null;
    asking = null;
  }

  /** The text a field holds: what the user typed, else the core's value. */
  function text(field: Field): string {
    const typedText = typed[field];
    if (typedText !== undefined) return typedText;
    if (field === 'price') return String(core.slicing.prices[shown?.id ?? ''] ?? '');
    if (field === 'currency') return core.slicing.currency;
    const v = shown?.values;
    if (!v) return '';
    switch (field) {
      case 'name':
        return v.name;
      case 'based_on':
        return v.based_on;
      case 'density':
        return String(v.density_g_per_cm3);
      case 'tensile_xy':
        return String(v.tensile_xy_mpa);
      case 'tensile_z':
        return String(v.tensile_z_mpa);
      case 'strength_condition':
        return v.strength_condition;
      case 'hdt':
        return v.heat_limit ? String(v.heat_limit.hdt_c) : '';
      case 'load':
        return v.heat_limit ? String(v.heat_limit.load_mpa) : LOADS[0];
      case 'heat_condition':
        return v.heat_limit?.condition ?? '';
      case 'shrink_min':
        return v.shrinkage ? String(v.shrinkage.min_pct) : '';
      case 'shrink_max':
        return v.shrinkage ? String(v.shrinkage.max_pct) : '';
      case 'perimeters':
        return String(v.min_wall_perimeters);
    }
  }

  const hasHeat = $derived(heatKnown ?? shown?.values?.heat_limit != null);
  const hasShrink = $derived(shrinkKnown ?? shown?.values?.shrinkage != null);

  /** The number a field holds, or `null` while it holds none. A comma counts as the decimal point. */
  function numberIn(field: Field): number | null {
    const raw = text(field).trim().replace(',', '.');
    const value = Number(raw);
    return raw === '' || !Number.isFinite(value) ? null : value;
  }

  /** The fields that hold no number the core can read, as they show now. */
  const unreadable = $derived.by(() => {
    const fields: Field[] = ['density', 'tensile_xy', 'tensile_z', 'perimeters'];
    if (hasHeat) fields.push('hdt');
    if (hasShrink) fields.push('shrink_min', 'shrink_max');
    return fields.filter((f) => numberIn(f) === null);
  });
  const notWhole = $derived.by(() => {
    const value = numberIn('perimeters');
    return value !== null && !Number.isInteger(value);
  });

  /** The values the form holds, or `null` while a field holds no number. The core checks the rules. */
  function draft(): MaterialValues | null {
    if (unreadable.length > 0 || notWhole) return null;
    const n = (field: Field) => numberIn(field) ?? 0;
    return {
      name: text('name'),
      based_on: text('based_on'),
      density_g_per_cm3: n('density'),
      tensile_xy_mpa: n('tensile_xy'),
      tensile_z_mpa: n('tensile_z'),
      strength_condition: text('strength_condition'),
      heat_limit: hasHeat ? { hdt_c: n('hdt'), load_mpa: Number(text('load')), condition: text('heat_condition') } : null,
      shrinkage: hasShrink ? { min_pct: n('shrink_min'), max_pct: n('shrink_max') } : null,
      min_wall_perimeters: n('perimeters'),
    };
  }

  /** The price in the form, or `null` while its field is empty. */
  const price = $derived(text('price').trim() === '' ? null : (numberIn('price') ?? Number.NaN));
  const priceWrong = $derived(price !== null && !(price >= 0 && price <= MAX_PRICE));
  const priceChanged = $derived(price !== (core.slicing.prices[shown?.id ?? ''] ?? null) || text('currency') !== core.slicing.currency);
  const valuesChanged = $derived.by(() => {
    const next = draft();
    return next !== null && shown?.values != null && JSON.stringify(next) !== JSON.stringify(shown.values);
  });
  /** Whether there is something to save, and every field holds what it should. */
  const changed = $derived(draft() !== null && !priceWrong && (valuesChanged || priceChanged));
  const editable = $derived(core.materials.editable && !busy);

  async function save(): Promise<void> {
    const values = draft();
    if (!shown || !values) return;
    const { id } = shown;
    const [perKg, currency] = priceChanged ? [price, text('currency')] : [undefined, ''];
    busy = true;
    refused = null;
    try {
      if (valuesChanged) {
        if (!(await core.saveMaterial(id, values))) {
          refused = core.failure;
          return;
        }
        typed = { price: typed.price, currency: typed.currency };
        heatKnown = undefined;
        shrinkKnown = undefined;
      }
      if (perKg !== undefined) {
        const kept = await core.setFilamentPrice(id, perKg, currency);
        if (!kept) refused = core.failure;
        // `io`: only the settings file did not take it, and it counts until the app closes.
        if (kept || refused?.code === 'io') typed.price = typed.currency = undefined;
      }
    } finally {
      busy = false;
    }
  }

  async function addCopy(): Promise<void> {
    const from = shown;
    if (!from?.values) return;
    busy = true;
    try {
      const id = await core.addMaterial(from.id, t('materials.copyName', { name: from.values.name }));
      if (id) {
        pick(id);
        await tick();
        list?.querySelector('[aria-pressed="true"]')?.scrollIntoView({ block: 'nearest' });
      } else {
        refused = core.failure;
      }
    } finally {
      busy = false;
    }
  }

  async function remove(): Promise<void> {
    const id = shown?.id;
    if (!id) return;
    busy = true;
    try {
      const wasAdded = shown?.origin === 'added';
      if (await core.removeMaterial(id)) {
        asking = null;
        typed = {};
        heatKnown = undefined;
        shrinkKnown = undefined;
        refused = null;
        if (wasAdded) picked = null;
      } else {
        refused = core.failure;
        asking = null;
      }
    } finally {
      busy = false;
    }
  }

  // Print prep asks for the price of a part's material: the field is at the
  // end of the form, and takes the focus once the dialog is open.
  let form = $state<HTMLElement>();
  $effect(() => {
    if (view.priceOf === null) return;
    view.priceOf = null;
    void tick().then(() => {
      const field = form?.querySelector<HTMLElement>('#material-price');
      field?.scrollIntoView({ block: 'center' });
      field?.focus();
    });
  });

  const named = () => ({ name: shown?.values?.name ?? shown?.id ?? '' });

  // Every button is a registered action (NF-20). They need the form, so
  // they live here, as the other settings' do.
  $effect.pre(() => {
    const removes = [
      actions.register({
        id: 'materials.save',
        label: () => 'materials.save',
        title: () => 'materials.saveTitle',
        params: named,
        palette: false,
        enabled: () => editable && changed,
        run: () => void save(),
      }),
      actions.register({
        id: 'materials.copy',
        label: () => 'materials.copy',
        title: () => 'materials.copyTitle',
        params: named,
        palette: false,
        enabled: () => editable && shown?.values != null,
        run: () => void addCopy(),
      }),
      actions.register({
        id: 'materials.restore',
        label: () => 'materials.restore',
        title: () => 'materials.restoreTitle',
        params: named,
        palette: false,
        enabled: () => editable && shown?.origin === 'edited' && asking === null,
        run: () => (asking = 'restore'),
      }),
      actions.register({
        id: 'materials.delete',
        label: () => 'materials.delete',
        title: () => 'materials.deleteTitle',
        params: named,
        palette: false,
        enabled: () => editable && shown?.origin === 'added' && asking === null,
        run: () => (asking = 'delete'),
      }),
      actions.register({
        id: 'materials.confirm',
        label: () => (asking === 'delete' ? 'materials.delete' : 'materials.restore'),
        title: () => (asking === 'delete' ? 'materials.deleteTitle' : 'materials.restoreTitle'),
        params: named,
        palette: false,
        enabled: () => editable && asking !== null,
        run: () => void remove(),
      }),
      actions.register({
        id: 'materials.cancel',
        label: () => 'materials.cancel',
        palette: false,
        enabled: () => asking !== null,
        run: () => (asking = null),
      }),
    ];
    return () => removes.forEach((r) => r());
  });

  // One action per material, to show it.
  $effect.pre(() => {
    const removes = core.materials.materials.map(({ id }) =>
      actions.register({
        id: `materials.pick.${id}`,
        label: () => 'materials.pick',
        title: () => 'materials.pickTitle',
        // The name as the slice has it now: a button keeps the action it
        // got first, so the label must not hold on to an older slice.
        params: () => ({ name: nameOf(id) }),
        palette: false,
        pressed: () => shown?.id === id,
        run: () => pick(id),
      }),
    );
    return () => removes.forEach((r) => r());
  });

  function onKeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.isComposing) {
      event.preventDefault();
      actions.run('materials.save');
    }
  }

  /** Keeps what the user typed. A text wraps in its field and still is one line: a pasted line break becomes a space. */
  function setField(field: Field, value: unknown): void {
    typed[field] = String(value ?? '').replace(/\s*[\r\n]+\s*/g, ' ');
  }

  /** The name of the material `id` as the slice has it now, or its id. */
  function nameOf(id: string): string {
    return core.materials.materials.find((m) => m.id === id)?.values?.name ?? id;
  }

  /** The line under a group: where its values come from. */
  function sourceLines(sources: Source[]): string[] {
    return sources.map((s) => t('materials.source', { title: s.title, url: s.url, checked: s.checked }));
  }
</script>

{#snippet origin(group: Source[])}
  {#if group.length === 0}
    <p class="source user">{t('materials.entered')}</p>
  {:else}
    {#each sourceLines(group) as line, i (i)}
      <p class="source">{line}</p>
    {/each}
  {/if}
{/snippet}

{#snippet numberField(field: Field, label: MessageKey, unit: MessageKey)}
  <div class="field">
    <label for={`material-${field}`}>{t(label)}</label>
    <input
      id={`material-${field}`}
      type="text"
      inputmode="decimal"
      autocomplete="off"
      spellcheck="false"
      aria-invalid={unreadable.includes(field) || (field === 'perimeters' && notWhole)}
      disabled={!core.materials.editable}
      bind:value={() => text(field), (value) => setField(field, value)}
      onkeydown={onKeydown}
    />
    <span class="unit">{t(unit)}</span>
  </div>
{/snippet}

<!-- A field as high as its text, so a long one shows whole. A webview that cannot size a field by its
     content keeps `rows`, enough for every built-in text, and lets the user pull the field higher. -->
{#snippet textField(field: Field, label: MessageKey, rows = 1)}
  <div class="field wide">
    <label for={`material-${field}`}>{t(label)}</label>
    <textarea
      id={`material-${field}`}
      {rows}
      autocomplete="off"
      spellcheck="false"
      disabled={!core.materials.editable}
      bind:value={() => text(field), (value) => setField(field, value)}
      onkeydown={onKeydown}
    ></textarea>
  </div>
{/snippet}

<p class="note">{t('materials.about')}</p>
{#if core.materials.error}
  <p class="bad" role="alert">
    {failureMessage(core.materials.error.code)}
    {t('materials.libraryError', { detail: core.materials.error.detail })}
  </p>
{:else if !core.materials.editable}
  <p class="note">{t('materials.opening')}</p>
{/if}
<div class="materials">
  <ul class="list" aria-label={t('materials.list')} bind:this={list}>
    {#each core.materials.materials as m (m.id)}
      <li>
        <ActionButton id={`materials.pick.${m.id}`} variant="text">
          <span class="name">{nameOf(m.id)}</span>
          {#if m.origin !== 'built_in'}<span class="origin">{t(ORIGINS[m.origin])}</span>{/if}
        </ActionButton>
      </li>
    {/each}
  </ul>
  {#if shown}
    <div class="card form" role="group" aria-labelledby="material-title" bind:this={form}>
      <div class="head">
        <h4 id="material-title">{shown.values?.name ?? shown.id}</h4>
        <span class="badge">{t(ORIGINS[shown.origin])}</span>
      </div>
      {#if shown.error || !shown.values || !shown.sources}
        <p class="bad" role="alert">{t('materials.unreadable', { detail: shown.error ?? '' })}</p>
      {:else}
        {@render textField('name', 'materials.name')}
        {@render textField('based_on', 'materials.basedOn')}
        <p class="note">{t('materials.basedOnNote')}</p>
        {#if shown.fit_material}
          <p class="note">{t('materials.fitMaterial', { name: nameOf(shown.fit_material) })}</p>
        {/if}

        <h5>{t('materials.density')}</h5>
        {@render numberField('density', 'materials.value', 'materials.unit.density')}
        {@render origin(shown.sources.density)}

        <h5>{t('materials.strength')}</h5>
        {@render numberField('tensile_xy', 'materials.tensileXy', 'materials.unit.mpa')}
        {@render numberField('tensile_z', 'materials.tensileZ', 'materials.unit.mpa')}
        {@render textField('strength_condition', 'materials.condition', 2)}
        {@render origin(shown.sources.strength)}

        <h5>{t('materials.heatLimit')}</h5>
        <label class="known">
          <input
            type="checkbox"
            checked={hasHeat}
            disabled={!core.materials.editable}
            onchange={(event) => (heatKnown = event.currentTarget.checked)}
          />
          {t('materials.heatKnown')}
        </label>
        {#if hasHeat}
          {@render numberField('hdt', 'materials.hdt', 'materials.unit.celsius')}
          <div class="field wide">
            <label for="material-load">{t('materials.load')}</label>
            <select
              id="material-load"
              disabled={!core.materials.editable}
              bind:value={() => text('load'), (value) => setField('load', value)}
            >
              {#each LOADS as load (load)}<option value={load}>{t(LOAD_LABELS[load])}</option>{/each}
            </select>
          </div>
          {@render textField('heat_condition', 'materials.condition', 2)}
          {@render origin(shown.sources.heat_limit)}
        {:else}
          <p class="note">{t('materials.notKnown')}</p>
        {/if}

        <h5>{t('materials.shrinkage')}</h5>
        <label class="known">
          <input
            type="checkbox"
            checked={hasShrink}
            disabled={!core.materials.editable}
            onchange={(event) => (shrinkKnown = event.currentTarget.checked)}
          />
          {t('materials.shrinkKnown')}
        </label>
        {#if hasShrink}
          {@render numberField('shrink_min', 'materials.shrinkMin', 'materials.unit.percent')}
          {@render numberField('shrink_max', 'materials.shrinkMax', 'materials.unit.percent')}
          {@render origin(shown.sources.shrinkage)}
        {:else}
          <p class="note">{t('materials.notKnown')}</p>
        {/if}

        <h5>{t('materials.minWall')}</h5>
        {@render numberField('perimeters', 'materials.perimeters', 'materials.unit.perimeters')}
        {@render origin(shown.sources.min_wall)}

        <h5>{t('materials.price')}</h5>
        <div class="field">
          <label for="material-price">{t('materials.perKg')}</label>
          <input
            id="material-price"
            type="text"
            inputmode="decimal"
            autocomplete="off"
            spellcheck="false"
            aria-invalid={priceWrong}
            placeholder={t('materials.priceNone')}
            disabled={!core.materials.editable}
            bind:value={() => text('price'), (value) => setField('price', value)}
            onkeydown={onKeydown}
          />
        </div>
        <div class="field">
          <label for="material-currency">{t('materials.currency')}</label>
          <select
            id="material-currency"
            class="currency"
            disabled={!core.materials.editable}
            bind:value={() => text('currency'), (value) => setField('currency', value)}
          >
            {#each CURRENCIES.includes(core.slicing.currency) ? CURRENCIES : [core.slicing.currency, ...CURRENCIES] as currency (currency)}
              <option value={currency}>{currency}</option>
            {/each}
          </select>
        </div>
        <p class="note">{t('materials.priceAbout')}</p>

        {#if priceWrong}<p class="bad" role="alert">{t('materials.priceNumber')}</p>{/if}
        {#if unreadable.length > 0}
          <p class="bad" role="alert">{t('materials.notANumber')}</p>
        {:else if notWhole}
          <p class="bad" role="alert">{t('materials.whole')}</p>
        {/if}
      {/if}
      {#if refused}
        <p class="bad" role="alert">{failureMessage(refused.code)} {refused.detail}</p>
      {/if}
      {#if asking}
        <!-- It may open below what shows of a long form. -->
        <div class="ask" role="group" aria-labelledby="material-ask" {@attach (ask) => ask.scrollIntoView({ block: 'nearest' })}>
          <p id="material-ask">
            {t(asking === 'delete' ? 'materials.askDelete' : 'materials.askRestore', named())}
          </p>
          <ActionButton id="materials.cancel" variant="text" tone="secondary" />
          <ActionButton id="materials.confirm" variant="text" tone="primary" />
        </div>
      {/if}
      <div class="buttons">
        {#if shown.origin === 'edited'}<ActionButton id="materials.restore" variant="text" />{/if}
        {#if shown.origin === 'added'}<ActionButton id="materials.delete" variant="text" />{/if}
        <div class="go">
          <ActionButton id="materials.copy" variant="text" tone="secondary" />
          <ActionButton id="materials.save" variant="text" tone="primary" />
        </div>
      </div>
    </div>
  {/if}
</div>

<style>
  .note {
    margin: 0 0 8px;
    font-size: 12px;
    color: var(--muted);
  }
  p.bad {
    margin: 0 0 8px;
    color: var(--bad);
    overflow-wrap: anywhere;
  }
  .materials {
    display: flex;
    gap: 14px;
    align-items: flex-start;
  }
  /* The list stays while the form beside it scrolls. The settings' section
     is the container: a longer list scrolls by itself. */
  .list {
    position: sticky;
    top: 0;
    width: 126px;
    max-height: 100cqh;
    overflow-y: auto;
    flex: none;
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .list li {
    flex: none;
  }
  .list :global(.tb) {
    width: 100%;
    display: flex;
    flex-direction: column;
    text-align: left;
    color: var(--muted);
  }
  .list :global(.tb:focus-visible) {
    outline-offset: -2px;
  }
  .list :global(.tb[aria-pressed='true']) {
    color: var(--text);
    background: var(--accent-soft);
  }
  /* One line; the button's tooltip names it whole. */
  .name {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .origin {
    font-size: 11px;
    line-height: 1.3;
    color: var(--accent);
  }
  .form {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 12px;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  h4 {
    margin: 0;
    min-width: 0;
    font-size: 13px;
    overflow-wrap: anywhere;
  }
  h5 {
    margin: 8px 0 0;
    font-size: 12px;
    font-weight: 600;
  }
  .badge {
    padding: 1px 6px;
    border-radius: 999px;
    font-size: 11px;
    color: var(--accent);
    background: var(--accent-soft);
    white-space: nowrap;
  }
  .field {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .field > label {
    flex: 0 1 178px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  /* A text or a choice needs the room more than its label does. */
  .field.wide > label {
    flex: none;
    width: 68px;
  }
  .field input,
  .field textarea,
  .field select {
    flex: 1 1 auto;
    min-width: 0;
    box-sizing: border-box;
    min-height: 28px;
    padding: 3px 8px;
    font: inherit;
    color: var(--text);
    background: var(--card);
    border: 1px solid var(--input-border);
    border-radius: 6px;
  }
  .field textarea {
    field-sizing: content;
    resize: none;
    overflow-wrap: anywhere;
  }
  @supports not (field-sizing: content) {
    .field textarea {
      resize: vertical;
    }
  }
  /* While the library database is not open, nothing can be typed. */
  .field :is(input, textarea, select):disabled {
    opacity: 0.5;
  }
  /* No choice is cut: one that is wider than the room beside its label goes below it. */
  .field:has(> select) {
    flex-wrap: wrap;
  }
  .field select {
    min-width: auto;
    max-width: 100%;
  }
  .field input {
    flex: 0 1 80px;
    font-variant-numeric: tabular-nums;
  }
  .field select.currency {
    flex: none;
  }
  .field input[aria-invalid='true'] {
    border-color: var(--bad);
  }
  .unit {
    color: var(--muted);
    font-size: 12px;
    white-space: nowrap;
  }
  .known {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
  }
  .source {
    margin: 0;
    font-size: 11px;
    color: var(--muted);
    overflow-wrap: anywhere;
    user-select: text;
  }
  .source.user {
    color: var(--warn);
  }
  .ask {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 8px;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--sunken);
  }
  .ask p {
    flex: 1 1 100%;
    margin: 0;
    overflow-wrap: anywhere;
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-top: 8px;
  }
  .buttons :global(.tb),
  .ask :global(.tb) {
    white-space: nowrap;
  }
  /* These two stay together, also where a long text beside them takes the line. */
  .go {
    display: flex;
    gap: 8px;
    margin-left: auto;
  }
</style>
