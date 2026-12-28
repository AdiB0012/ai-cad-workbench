<script lang="ts">
  // The form of a component (F-402), which the library opens to edit one or
  // to enter a new one: its sizes from the mounting face, its mounting
  // holes, the room it needs, weight, electrical data, price and license.
  // Each group of values says what it rests on: a source, the user's ruler,
  // or nothing. With the maker's files (F-403), each field says where its
  // value stands, and one that waits for the user shows what to pick from.
  // The library holds what is typed and saves it.
  import { getContext, type Snippet } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { ComponentFeature, ComponentSpec, FileField, FileOffer } from '../lib/core';
  import { fileName, groupsFromFiles, mayBeEmpty, originOf } from '../lib/component-files';
  import {
    CATEGORIES,
    draftOf,
    emptyHoles,
    emptyZone,
    FEATURES,
    FIELDS,
    fieldsOf,
    formOf,
    groupsOf,
    isBeside,
    liesDown,
    numbersOf,
    THREADS,
    ZONE_KINDS,
    ZONE_SIDES,
    type ComponentForm,
    type GroupId,
    type HolesNumber,
    type Presence,
  } from '../lib/component-form';
  import { componentTitle, originText, quotesOf, sizeNumber, titleOf, valueText } from '../lib/component-text';
  import { t, type MessageKey } from '../lib/i18n/index.svelte';
  import ActionButton from './ActionButton.svelte';
  import ComponentDrawing from './ComponentDrawing.svelte';

  const {
    form,
    spec,
    bad,
    editable,
    files = [],
    waiting = [],
    aside,
    url = null,
    onedit,
    onenter,
    onpick,
    onleave,
    onurl,
  }: {
    form: ComponentForm;
    /** What the library holds of the component now; `null` for a new one. */
    spec: ComponentSpec | null;
    /** The fields that hold no number yet. */
    bad: ReadonlySet<string>;
    /** Whether the library can keep changes. */
    editable: boolean;
    /** What the maker's files say of the fields (F-403). */
    files?: readonly FileField[];
    /** Those of them that wait for the user to decide. */
    waiting?: readonly FileField[];
    /** What stands over the drawing. */
    aside?: Snippet;
    /** Where the maker's files are from, as the user typed it; `null` without files. */
    url?: string | null;
    onedit: (change: (form: ComponentForm) => void) => void;
    /** Enter in a field. */
    onenter: () => void;
    /** The user picks one of the values the files give for the field. */
    onpick?: (name: string, offer: FileOffer) => void;
    /** The user takes none of them, and the field stays empty. */
    onleave?: (name: string) => void;
    onurl?: (url: string) => void;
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

  /** What the user can do for each field that waits: one button for each value, and one for none of them. */
  $effect.pre(() => {
    const removes = waiting.flatMap((field) => {
      const words = (value: string) => ({ value, field: fieldLabel(field.name) });
      return [
        ...field.offers.map((offer, i) =>
          actions.register({
            id: `components.files.use.${field.name}.${i}`,
            label: () => 'components.files.use',
            title: () => 'components.files.useTitle',
            params: () => words(valueText(field.name, offer.value)),
            palette: false,
            enabled: () => editable,
            run: () => onpick?.(field.name, offer),
          }),
        ),
        actions.register({
          id: `components.files.leave.${field.name}`,
          label: () => 'components.files.leave',
          title: () => 'components.files.leaveTitle',
          params: () => words(''),
          palette: false,
          enabled: () => editable,
          run: () => onleave?.(field.name),
        }),
      ];
    });
    return () => removes.forEach((r) => r());
  });

  /** What the form calls the files' field `name`. */
  function fieldLabel(name: string): string {
    const key = name.split('.').at(-1)!;
    if (name === 'maker' || name === 'model' || name === 'category') return t(`components.${name}`);
    if (name.startsWith('mount.')) return t(key === 'thread' || key === 'kind' || key === 'layout' ? `components.holes.${key}` : HOLES_LABELS[key as HolesNumber]);
    const field = FIELDS[name.split('.')[0] as keyof typeof FIELDS].find((f) => f.key === key);
    return t(field!.label);
  }

  const waits = (name: string): FileField | undefined => {
    const at = fileName(form, name);
    return waiting.find((field) => field.name === at);
  };
  /** The words under the field, if the files say anything of its value. */
  const described = (name: string): string | undefined => (waits(name) || originOf(form, name, files) ? `from-${name}` : undefined);
  const cited = $derived(files.length > 0 ? groupsFromFiles(form, files) : {});
  /** The files hold values for the group that the user has yet to pick from, so nobody entered it. */
  const undecided = (group: GroupId): boolean => waiting.some((field) => field.name.startsWith(`${group}.`));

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
      return source ? [t('components.source', { title: titleOf(key, source) })] : [];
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
      class:waits={waits(name) !== undefined}
      aria-invalid={bad.has(name)}
      aria-describedby={described(name)}
      disabled={!editable}
      bind:value={() => value, (next) => set(String(next ?? ''))}
      onkeydown={onKeydown}
    />
    {#if unit}<span class="unit">{t(unit)}</span>{/if}
  </div>
  {@render fromFiles(name)}
{/snippet}

<!-- Where the value stands in the maker's files, or what to pick from. The words of a datasheet show as text (F-810). -->
{#snippet fromFiles(name: string)}
  {@const wait = waits(name)}
  {#if wait}
    <div class="wait" id={`from-${name}`} role="group" aria-label={t('components.files.choices', { field: fieldLabel(wait.name) })}>
      <p>
        {wait.hole_mm !== undefined
          ? t('components.files.whichScrew', { size: sizeNumber(wait.hole_mm) })
          : t(wait.state === 'check' ? 'components.files.check' : 'components.files.differs')}
      </p>
      {#each wait.offers as offer, i (i)}
        <div class="offer">
          <ActionButton id={`components.files.use.${wait.name}.${i}`} variant="text" tone="secondary" />
          <span title={quotesOf(offer)}>{originText(offer)}</span>
        </div>
      {/each}
      {#if mayBeEmpty(form, wait.name)}<div class="offer"><ActionButton id={`components.files.leave.${wait.name}`} variant="text" /></div>{/if}
    </div>
  {:else if files.length > 0}
    {@const origin = originOf(form, name, files)}
    {#if origin}<p class="from" id={`from-${name}`} title={quotesOf(origin)}>{originText(origin)}</p>{/if}
  {/if}
{/snippet}

{#snippet options(name: string, value: string, choices: { value: string; label: string }[], set: (value: string) => void, label?: string)}
  <select
    id={`component-${name}`}
    class:waits={waits(name) !== undefined}
    aria-label={label}
    aria-describedby={described(name)}
    disabled={!editable}
    bind:value={() => value, (next) => set(String(next))}
  >
    {#if value === '' && !choices.some((c) => c.value === '')}<option value="" disabled>{t('components.files.choose')}</option>{/if}
    {#each choices as choice (choice.value)}<option value={choice.value}>{choice.label}</option>{/each}
  </select>
{/snippet}

{#snippet choice(name: string, label: string, value: string, choices: { value: string; label: string }[], set: (value: string) => void)}
  <div class="field wide">
    <label for={`component-${name}`}>{label}</label>
    {@render options(name, value, choices, set)}
  </div>
  {@render fromFiles(name)}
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
    {#if !form.measured[group] && !cited[group] && !undecided(group)}<p class="source user">{t('components.entered')}</p>{/if}
  {/each}
{/snippet}

<div class="edit">
  <div class="beside" class:long={aside}>
    {@render aside?.()}
    <div class="card drawn">
      {#if now.envelope}<ComponentDrawing spec={{ ...now, envelope: now.envelope, unknown: liesDown(form) ? ['eyes'] : [] }} height={Math.round(Math.min(340, Math.max(210, tall * 0.33)))} />{/if}
      <p class="note">{t(liesDown(form) ? 'components.frameLying' : 'components.frame')}</p>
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
    {#each groupsOf(form) as group (group)}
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
                {#if isBeside(row.side)}
                  {#each ['from_mm', 'to_mm'] as const as key (key)}
                    {@render input(
                      `keep_out.${i}.${key}`,
                      t(`components.zones.${key}`),
                      row[key],
                      (v) => onedit((f) => (f.zones[i]![key] = v)),
                      'components.unit.mm',
                    )}
                  {/each}
                  <p class="note">{t('components.zones.wholeHeight')}</p>
                {/if}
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
                  field.options.map((o) => ({ value: o.value, label: o.label ? t(o.label) : o.value })),
                  (v) => onedit((f) => (f.text[name] = v)),
                )}
              {:else}
                {@render input(
                  name,
                  t(field.label),
                  form.text[name] ?? '',
                  (v) => onedit((f) => (f.text[name] = v)),
                  field.unit,
                  !field.word,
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
      {#if url !== null}{@render input('files.url', t('components.files.url'), url, (v) => onurl?.(v), null, false)}{/if}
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
  /* With the files over the drawing, the drawing alone stays in sight. */
  .long {
    position: static;
    align-self: stretch;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .long .drawn {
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
    .beside,
    .long .drawn {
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
  .field input.waits,
  select.waits {
    border-color: var(--warn);
  }
  /* Under the field, where its value starts. */
  .from {
    margin: -4px 0 2px;
    font-size: 11px;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .wait {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--warn-soft);
    font-size: 12px;
  }
  .wait p {
    margin: 0;
  }
  .offer {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .offer :global(.tb) {
    flex: none;
    max-width: 60%;
    padding: 3px 9px;
    min-height: 0;
    overflow-wrap: anywhere;
  }
  .offer span {
    min-width: 0;
    color: var(--muted);
    overflow-wrap: anywhere;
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
