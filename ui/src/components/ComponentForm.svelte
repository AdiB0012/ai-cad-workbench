<script lang="ts">
  // The form of a component (F-402), which the library opens to edit one or
  // to enter a new one: its sizes from the mounting face, its mounting
  // holes, the room it needs, weight, electrical data, price and license.
  // Each group of values says what it rests on: a source, the user's ruler,
  // or nothing. The library holds what is typed and saves it.
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { ComponentFeature, ComponentSpec } from '../lib/core';
  import {
    CATEGORIES,
    draftOf,
    emptyHoles,
    emptyZone,
    FEATURES,
    FIELDS,
    fieldsOf,
    formOf,
    GROUPS,
    numbersOf,
    THREADS,
    ZONE_KINDS,
    ZONE_SIDES,
    type ComponentForm,
    type GroupId,
    type HolesNumber,
    type Presence,
  } from '../lib/component-form';
  import { componentTitle } from '../lib/component-text';
  import { t, type MessageKey } from '../lib/i18n/index.svelte';
  import ActionButton from './ActionButton.svelte';
  import ComponentDrawing from './ComponentDrawing.svelte';

  const {
    form,
    spec,
    bad,
    editable,
    onedit,
    onenter,
  }: {
    form: ComponentForm;
    /** What the library holds of the component now; `null` for a new one. */
    spec: ComponentSpec | null;
    /** The fields that hold no number yet. */
    bad: ReadonlySet<string>;
    /** Whether the library can keep changes. */
    editable: boolean;
    onedit: (change: (form: ComponentForm) => void) => void;
    /** Enter in a field. */
    onenter: () => void;
  } = $props();

  const actions = getContext<Actions>('actions');
  let tall = $state(900);
  const now = $derived(draftOf(form).groups);

  const HOLES_LABELS: Record<HolesNumber, MessageKey> = {
    pitch_circle_mm: 'components.holes.circle',
    count: 'components.holes.count',
    first_deg: 'components.holes.first',
    spacing_x_mm: 'components.holes.spacingX',
    spacing_y_mm: 'components.holes.spacingY',
    depth_mm: 'components.holes.depth',
    diameter_mm: 'components.diameter',
  };

  // Every button is a registered action (NF-20): one more row, and one per
  // row that can be taken away.
  $effect.pre(() => {
    const removes = [
      actions.register({
        id: 'components.holes.add',
        label: () => 'components.holes.add',
        palette: false,
        enabled: () => editable && form.holes.length < 6,
        run: () => onedit((f) => f.holes.push(emptyHoles())),
      }),
      actions.register({
        id: 'components.zones.add',
        label: () => 'components.zones.add',
        palette: false,
        enabled: () => editable && form.zones.length < 8,
        run: () => onedit((f) => f.zones.push(emptyZone())),
      }),
    ];
    return () => removes.forEach((r) => r());
  });
  $effect.pre(() => {
    const removes = [
      ...form.holes.map((_, i) =>
        actions.register({
          id: `components.holes.remove.${i}`,
          label: () => 'components.holes.remove',
          title: () => 'components.holes.removeTitle',
          params: () => ({ count: String(i + 1) }),
          palette: false,
          enabled: () => editable,
          run: () => onedit((f) => f.holes.splice(i, 1)),
        }),
      ),
      ...form.zones.map((_, i) =>
        actions.register({
          id: `components.zones.remove.${i}`,
          label: () => 'components.holes.remove',
          title: () => 'components.zones.removeTitle',
          params: () => ({ count: String(i + 1) }),
          palette: false,
          enabled: () => editable,
          run: () => onedit((f) => f.zones.splice(i, 1)),
        }),
      ),
    ];
    return () => removes.forEach((r) => r());
  });

  function onKeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.isComposing) {
      event.preventDefault();
      onenter();
    }
  }

  function setPresence(group: GroupId, presence: Presence): void {
    onedit((f) => {
      f.presence[group] = presence;
      if (presence !== 'known') f.measured[group] = false;
      if (presence === 'known' && group === 'mount' && f.holes.length === 0) f.holes.push(emptyHoles());
      if (presence === 'known' && group === 'keep_out' && f.zones.length === 0) f.zones.push(emptyZone());
    });
  }

  const presences = (group: GroupId): Presence[] =>
    FEATURES.includes(group as ComponentFeature) ? ['none', 'unknown', 'known'] : ['none', 'known'];

  /** The sources of the saved group. A group the user is changing is theirs, and so is a component they give another name. */
  function sourcesOf(group: GroupId): string[] {
    const typed = now[group];
    if (!spec || !typed) return [];
    const saved = draftOf(formOf(spec)).groups[group];
    const values = (g: object | null | undefined) => JSON.stringify({ ...g, measured: false });
    if (values(typed) !== values(saved) || componentTitle(form) !== componentTitle(spec)) return [];
    return (spec[group]?.cite ?? []).flatMap((key) => {
      const source = spec.sources?.[key];
      return source ? [t('components.source', { title: source.title })] : [];
    });
  }
</script>

<svelte:window bind:innerHeight={tall} />

{#snippet input(name: string, label: string, value: string, set: (value: string) => void, unit: MessageKey | null, decimal = true)}
  <div class="field" class:wide={!decimal}>
    <label for={`component-${name}`}>{label}</label>
    <input
      id={`component-${name}`}
      type="text"
      inputmode={decimal ? 'decimal' : 'text'}
      autocomplete="off"
      spellcheck="false"
      class:bad={bad.has(name)}
      aria-invalid={bad.has(name)}
      disabled={!editable}
      bind:value={() => value, (next) => set(String(next ?? ''))}
      onkeydown={onKeydown}
    />
    {#if unit}<span class="unit">{t(unit)}</span>{/if}
  </div>
{/snippet}

{#snippet options(name: string, value: string, choices: { value: string; label: string }[], set: (value: string) => void, label?: string)}
  <select id={`component-${name}`} aria-label={label} disabled={!editable} bind:value={() => value, (next) => set(String(next))}>
    {#each choices as choice (choice.value)}<option value={choice.value}>{choice.label}</option>{/each}
  </select>
{/snippet}

{#snippet choice(name: string, label: string, value: string, choices: { value: string; label: string }[], set: (value: string) => void)}
  <div class="field wide">
    <label for={`component-${name}`}>{label}</label>
    {@render options(name, value, choices, set)}
  </div>
{/snippet}

{#snippet provenance(group: GroupId)}
  <label class="known">
    <input
      type="checkbox"
      checked={form.measured[group]}
      disabled={!editable}
      onchange={(event) => {
        const on = event.currentTarget.checked;
        onedit((f) => (f.measured[group] = on));
      }}
    />
    {t('components.measured')}
  </label>
  {#each sourcesOf(group) as line, i (i)}
    <p class="source">{line}</p>
  {:else}
    {#if !form.measured[group]}<p class="source user">{t('components.entered')}</p>{/if}
  {/each}
{/snippet}

<div class="edit">
  <div class="beside">
    <div class="card drawn">
      {#if now.envelope}<ComponentDrawing spec={{ ...now, envelope: now.envelope }} height={Math.round(Math.min(340, Math.max(210, tall * 0.33)))} />{/if}
      <p class="note">{t('components.frame')}</p>
    </div>
  </div>
  <div class="groups">
    <div class="card" role="group" aria-label={t('components.name')}>
      {@render input('maker', t('components.maker'), form.maker, (v) => onedit((f) => (f.maker = v)), null, false)}
      {@render input('model', t('components.model'), form.model, (v) => onedit((f) => (f.model = v)), null, false)}
      {@render choice(
        'category',
        t('components.category'),
        form.category,
        CATEGORIES.map((c) => ({ value: c, label: t(`components.category.${c}`) })),
        (v) => onedit((f) => (f.category = v as ComponentForm['category'])),
      )}
    </div>
    {#each GROUPS as group (group)}
      <div class="card" class:empty={form.presence[group] !== 'known'} role="group" aria-labelledby={`component-group-${group}`}>
        <div class="head">
          <h4 id={`component-group-${group}`}>{t(`components.group.${group}`)}</h4>
          {#if group !== 'envelope'}
            {@render options(
              `${group}.presence`,
              form.presence[group],
              presences(group).map((p) => ({ value: p, label: t(`components.presence.${p}`) })),
              (v) => setPresence(group, v as Presence),
              t('components.presence'),
            )}
          {/if}
        </div>
        {#if form.presence[group] === 'known'}
          {#if group === 'mount'}
            {#each form.holes as row, i (i)}
              <div class="row" role="group" aria-label={t('components.holes.row', { count: String(i + 1) })}>
                {@render choice(
                  `mount.${i}.thread`,
                  t('components.holes.thread'),
                  row.thread,
                  THREADS.map((thread) => ({ value: thread, label: thread })),
                  (v) => onedit((f) => (f.holes[i]!.thread = v)),
                )}
                {@render choice(
                  `mount.${i}.kind`,
                  t('components.holes.kind'),
                  row.kind,
                  (['threaded', 'plain'] as const).map((k) => ({ value: k, label: t(`components.holes.${k}`) })),
                  (v) => onedit((f) => (f.holes[i]!.kind = v as typeof row.kind)),
                )}
                {@render choice(
                  `mount.${i}.layout`,
                  t('components.holes.layout'),
                  row.layout,
                  (['circle', 'grid'] as const).map((l) => ({ value: l, label: t(`components.holes.layout.${l}`) })),
                  (v) => onedit((f) => (f.holes[i]!.layout = v as typeof row.layout)),
                )}
                {#each numbersOf(row) as { key } (key)}
                  {@render input(
                    `mount.${i}.${key}`,
                    t(HOLES_LABELS[key]),
                    row[key],
                    (v) => onedit((f) => (f.holes[i]![key] = v)),
                    key === 'count' ? null : key === 'first_deg' ? 'components.unit.degrees' : 'components.unit.mm',
                  )}
                {/each}
                {#if form.holes.length > 1}<ActionButton id={`components.holes.remove.${i}`} variant="text" />{/if}
              </div>
            {/each}
            <div><ActionButton id="components.holes.add" variant="text" /></div>
          {:else if group === 'keep_out'}
            {#each form.zones as row, i (i)}
              <div class="row" role="group" aria-label={t('components.zones.row', { count: String(i + 1) })}>
                {@render choice(
                  `keep_out.${i}.zone`,
                  t('components.zones.zone'),
                  row.zone,
                  ZONE_KINDS.map((z) => ({ value: z, label: t(`components.zone.${z}`) })),
                  (v) => onedit((f) => (f.zones[i]!.zone = v as typeof row.zone)),
                )}
                {@render choice(
                  `keep_out.${i}.side`,
                  t('components.zones.side'),
                  row.side,
                  ZONE_SIDES.map((s) => ({ value: s, label: t(`components.side.${s}`) })),
                  (v) => onedit((f) => (f.zones[i]!.side = v as typeof row.side)),
                )}
                {@render input(
                  `keep_out.${i}.reach_mm`,
                  t('components.zones.reach'),
                  row.reach_mm,
                  (v) => onedit((f) => (f.zones[i]!.reach_mm = v)),
                  'components.unit.mm',
                )}
                {#if form.zones.length > 1}<ActionButton id={`components.zones.remove.${i}`} variant="text" />{/if}
              </div>
            {/each}
            <div><ActionButton id="components.zones.add" variant="text" /></div>
          {:else}
            {#each fieldsOf(form, group as keyof typeof FIELDS) as field (field.key)}
              {@const name = `${group}.${field.key}`}
              {#if field.options}
                {@render choice(
                  name,
                  t(field.label),
                  form.text[name] ?? '',
                  field.options.map((o) => ({ value: o.value, label: t(o.label) })),
                  (v) => onedit((f) => (f.text[name] = v)),
                )}
              {:else}
                {@render input(
                  name,
                  t(field.label),
                  form.text[name] ?? '',
                  (v) => onedit((f) => (f.text[name] = v)),
                  field.unit,
                )}
              {/if}
            {/each}
          {/if}
          {@render provenance(group)}
        {/if}
      </div>
    {/each}
    <div class="card" role="group" aria-labelledby="component-group-more">
      <div class="head"><h4 id="component-group-more">{t('components.group.more')}</h4></div>
      {@render input('price.amount', t('components.price'), form.amount, (v) => onedit((f) => (f.amount = v)), null)}
      {@render input('price.currency', t('components.currency'), form.currency, (v) => onedit((f) => (f.currency = v)), null, false)}
      {@render input('note', t('components.note'), form.note, (v) => onedit((f) => (f.note = v)), null, false)}
      {@render input('license', t('components.license'), form.license, (v) => onedit((f) => (f.license = v)), null, false)}
    </div>
  </div>
</div>

<style>
  .edit {
    display: grid;
    grid-template-columns: minmax(280px, 1fr) minmax(0, 2fr);
    gap: 16px;
    align-items: start;
  }
  /* The drawing follows what is typed, so it stays in sight. */
  .beside {
    position: sticky;
    top: 0;
  }
  .drawn {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px;
  }
  /* As many columns as fit, filled from the top. The cards are of very different heights. */
  .groups {
    columns: 300px;
    column-gap: 16px;
  }
  @container library (max-width: 620px) {
    .edit {
      grid-template-columns: minmax(0, 1fr);
    }
    .beside {
      position: static;
    }
  }
  .groups > .card {
    break-inside: avoid;
    margin-bottom: 14px;
    padding: 12px 14px;
    display: flex;
    flex-direction: column;
    gap: 7px;
  }
  .groups > .empty {
    background: none;
    box-shadow: none;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .head select {
    flex: 0 1 auto;
    min-width: 0;
    max-width: 190px;
  }
  h4 {
    margin: 0;
    font-size: 13px;
    font-weight: 600;
  }
  .row {
    display: flex;
    flex-direction: column;
    gap: 7px;
    padding: 9px 10px;
    border-radius: 8px;
    background: var(--sunken);
  }
  .field {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .field > label {
    width: 140px;
    flex: none;
    color: var(--muted);
  }
  /* A name or a choice needs the room more than its label does. */
  .field.wide > label {
    width: 84px;
  }
  .field input,
  select {
    flex: 1;
    min-width: 0;
    box-sizing: border-box;
    height: 28px;
    padding: 3px 8px;
    font: inherit;
    color: var(--text);
    background: var(--card);
    border: 1px solid var(--input-border);
    border-radius: 6px;
  }
  .field input[inputmode='decimal'] {
    flex: 0 1 90px;
    font-variant-numeric: tabular-nums;
  }
  .field input.bad {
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
  .note,
  .source {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .source.user {
    color: var(--warn);
  }
</style>
