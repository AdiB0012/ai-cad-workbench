<script lang="ts">
  // Settings > Component library (F-400, F-402): the motors, servos,
  // batteries and other bought parts to design around. The form holds a
  // component's whole spec: its sizes from the mounting face, its mounting
  // holes, the room it needs, weight, electrical data, price and license.
  // Each group of values says what it rests on: a source, the user's
  // ruler, or nothing. The window sends the values; the core decides which
  // still cite a source and keeps the user's components in the library
  // database. Nothing is saved before Save, a new component included.
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { ComponentFeature, ComponentView, Failure } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import {
    CATEGORIES,
    copyOf,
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
  import { componentTitle, unmeasuredText } from '../lib/component-text';
  import { failureMessage, t, type MessageKey } from '../lib/i18n/index.svelte';
  import ActionButton from './ActionButton.svelte';
  import ComponentDrawing from './ComponentDrawing.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');

  const ORIGINS: Record<ComponentView['origin'], MessageKey> = {
    built_in: 'components.origin.builtIn',
    edited: 'components.origin.edited',
    added: 'components.origin.added',
  };
  const HOLES_LABELS: Record<HolesNumber, MessageKey> = {
    pitch_circle_mm: 'components.holes.circle',
    count: 'components.holes.count',
    first_deg: 'components.holes.first',
    spacing_x_mm: 'components.holes.spacingX',
    spacing_y_mm: 'components.holes.spacingY',
    depth_mm: 'components.holes.depth',
    diameter_mm: 'components.diameter',
  };

  const list = $derived(core.components.components);
  /** The component the user picked; the first one until then. `null` shows a new one. */
  let picked = $state<string | null | undefined>(undefined);
  const shown = $derived(picked === null ? null : (list.find((c) => c.id === picked) ?? list[0] ?? null));
  /** What the form holds since the user changed it; the shown component's values until then. */
  let edits = $state<ComponentForm | null>(null);
  const form = $derived(edits ?? formOf(shown?.spec ?? null));
  let busy = $state(false);
  /** Why the core refused the last command, until the next one works. */
  let refused = $state<Failure | null>(null);
  /** The step that waits for the user's OK. */
  let asking = $state<'restore' | 'delete' | null>(null);

  function show(id: string | null, start: ComponentForm | null = null): void {
    picked = id;
    edits = start;
    refused = null;
    asking = null;
  }

  /** Changes the form: from here on it holds the user's values. */
  function edit(change: (form: ComponentForm) => void): void {
    const next = structuredClone($state.snapshot(form)) as ComponentForm;
    change(next);
    edits = next;
  }

  const checked = $derived(draftOf(form));
  /** The fields that hold no number yet. An empty form does not start out red. */
  const bad = $derived(new Set(edits === null ? [] : checked.bad));
  const reason = $derived<MessageKey>(
    bad.has('model')
      ? 'components.needsModel'
      : [...bad].every((name) => name.endsWith('.count'))
        ? 'components.notWhole'
        : 'components.notANumber',
  );
  const changed = $derived(
    checked.draft !== null &&
      (shown?.spec == null || JSON.stringify(checked.draft) !== JSON.stringify(draftOf(formOf(shown.spec)).draft)),
  );
  const editable = $derived(core.components.editable && !busy);
  const title = $derived(`${form.maker} ${form.model}`.trim());

  async function during(work: () => Promise<boolean>): Promise<void> {
    busy = true;
    try {
      refused = (await work()) ? null : core.failure;
    } finally {
      busy = false;
    }
  }

  const save = () =>
    during(async () => {
      if (!checked.draft) return true;
      const id = await core.saveComponent(shown?.id ?? null, checked.draft);
      if (id !== null) show(id);
      return id !== null;
    });

  const remove = () =>
    during(async () => {
      const id = shown?.id;
      if (!id) return true;
      const wasAdded = shown?.origin === 'added';
      asking = null;
      const removed = await core.removeComponent(id);
      if (removed) show(wasAdded ? (list[0]?.id ?? null) : id);
      return removed;
    });

  const named = () => ({ name: shown ? titleOf(shown.id) : title });

  /** The name of the component `id` as the slice has it now, or its id. */
  function titleOf(id: string): string {
    const spec = list.find((c) => c.id === id)?.spec;
    return spec ? componentTitle(spec) : id;
  }

  // Every button is a registered action (NF-20); they need the form.
  $effect.pre(() => {
    const removes = [
      actions.register({
        id: 'components.new',
        label: () => 'components.new',
        title: () => 'components.newTitle',
        palette: false,
        pressed: () => shown === null,
        enabled: () => editable,
        run: () => show(null),
      }),
      actions.register({
        id: 'components.save',
        label: () => 'components.save',
        title: () => 'components.saveTitle',
        params: () => ({ name: title }),
        palette: false,
        enabled: () => editable && changed,
        run: () => void save(),
      }),
      actions.register({
        id: 'components.copy',
        label: () => 'components.copy',
        title: () => 'components.copyTitle',
        params: named,
        palette: false,
        enabled: () => editable && shown?.spec != null,
        run: () => {
          const spec = shown?.spec;
          if (spec) show(null, copyOf(spec, t('components.copyName', { name: spec.model })));
        },
      }),
      actions.register({
        id: 'components.restore',
        label: () => 'components.restore',
        title: () => 'components.restoreTitle',
        params: named,
        palette: false,
        enabled: () => editable && shown?.origin === 'edited' && asking === null,
        run: () => (asking = 'restore'),
      }),
      actions.register({
        id: 'components.delete',
        label: () => 'components.delete',
        title: () => 'components.deleteTitle',
        params: named,
        palette: false,
        enabled: () => editable && shown?.origin === 'added' && asking === null,
        run: () => (asking = 'delete'),
      }),
      actions.register({
        id: 'components.confirm',
        label: () => (asking === 'delete' ? 'components.delete' : 'components.restore'),
        title: () => (asking === 'delete' ? 'components.deleteTitle' : 'components.restoreTitle'),
        params: named,
        palette: false,
        enabled: () => editable && asking !== null,
        run: () => void remove(),
      }),
      actions.register({
        id: 'components.cancel',
        label: () => 'components.cancel',
        palette: false,
        enabled: () => asking !== null,
        run: () => (asking = null),
      }),
      actions.register({
        id: 'components.holes.add',
        label: () => 'components.holes.add',
        palette: false,
        enabled: () => editable && form.holes.length < 6,
        run: () => edit((f) => f.holes.push(emptyHoles())),
      }),
      actions.register({
        id: 'components.zones.add',
        label: () => 'components.zones.add',
        palette: false,
        enabled: () => editable && form.zones.length < 8,
        run: () => edit((f) => f.zones.push(emptyZone())),
      }),
    ];
    return () => removes.forEach((r) => r());
  });

  // One action per component, to show it.
  $effect.pre(() => {
    const removes = list.map(({ id }) =>
      actions.register({
        id: `components.pick.${id}`,
        label: () => 'components.pick',
        title: () => 'components.pickTitle',
        params: () => ({ name: titleOf(id) }),
        palette: false,
        pressed: () => shown?.id === id,
        run: () => {
          if (shown?.id !== id) show(id);
        },
      }),
    );
    return () => removes.forEach((r) => r());
  });

  // And one per row that can be taken away.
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
          run: () => edit((f) => f.holes.splice(i, 1)),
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
          run: () => edit((f) => f.zones.splice(i, 1)),
        }),
      ),
    ];
    return () => removes.forEach((r) => r());
  });

  function onKeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.isComposing) {
      event.preventDefault();
      actions.run('components.save');
    }
  }

  function setPresence(group: GroupId, presence: Presence): void {
    edit((f) => {
      f.presence[group] = presence;
      if (presence !== 'known') f.measured[group] = false;
      if (presence === 'known' && group === 'mount' && f.holes.length === 0) f.holes.push(emptyHoles());
      if (presence === 'known' && group === 'keep_out' && f.zones.length === 0) f.zones.push(emptyZone());
    });
  }

  const presences = (group: GroupId): Presence[] =>
    FEATURES.includes(group as ComponentFeature) ? ['none', 'unknown', 'known'] : ['none', 'known'];

  /** What the shown component's saved group rests on. A group the user is changing is theirs. */
  function sourceLines(group: GroupId): string[] {
    const spec = shown?.spec;
    const now = checked.groups[group];
    if (!spec || !now) return [];
    const saved = draftOf(formOf(spec)).groups[group];
    const values = (g: object | null | undefined) => JSON.stringify({ ...g, measured: false });
    if (values(now) !== values(saved) || title !== componentTitle(spec)) return [];
    return (spec[group]?.cite ?? []).flatMap((key) => {
      const s = spec.sources?.[key];
      return s ? [t('components.source', { title: s.title, url: s.url, checked: s.checked })] : [];
    });
  }
</script>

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
      disabled={!core.components.editable}
      bind:value={() => value, (next) => set(String(next ?? ''))}
      onkeydown={onKeydown}
    />
    {#if unit}<span class="unit">{t(unit)}</span>{/if}
  </div>
{/snippet}

{#snippet choice(name: string, label: string, value: string, options: { value: string; label: string }[], set: (value: string) => void)}
  <div class="field wide">
    <label for={`component-${name}`}>{label}</label>
    <select
      id={`component-${name}`}
      disabled={!core.components.editable}
      bind:value={() => value, (next) => set(String(next))}
    >
      {#each options as option (option.value)}<option value={option.value}>{option.label}</option>{/each}
    </select>
  </div>
{/snippet}

{#snippet provenance(group: GroupId)}
  <label class="known">
    <input
      type="checkbox"
      checked={form.measured[group]}
      disabled={!core.components.editable}
      onchange={(event) => {
        const on = event.currentTarget.checked;
        edit((f) => (f.measured[group] = on));
      }}
    />
    {t('components.measured')}
  </label>
  {@const lines = sourceLines(group)}
  {#each lines as line, i (i)}
    <p class="source">{line}</p>
  {:else}
    {#if !form.measured[group]}<p class="source user">{t('components.entered')}</p>{/if}
  {/each}
{/snippet}

<p class="note about">{t('components.about')}</p>
{#if core.components.error}
  <p class="bad" role="alert">
    {failureMessage(core.components.error.code)}
    {t('components.libraryError', { detail: core.components.error.detail })}
  </p>
{:else if !core.components.editable}
  <p class="note">{t('components.opening')}</p>
{/if}
<div class="components">
  <div class="side">
    <ActionButton id="components.new" variant="text" />
    {#each CATEGORIES as category (category)}
      {@const members = list.filter((c) => (c.spec?.category ?? 'other') === category)}
      {#if members.length > 0}
        <h4 id={`components-${category}`}>{t(`components.category.${category}`)}</h4>
        <ul class="list" aria-labelledby={`components-${category}`}>
          {#each members as c (c.id)}
            <li>
              <ActionButton id={`components.pick.${c.id}`} variant="text" />
              {#if c.origin !== 'built_in'}<span class="badge">{t(ORIGINS[c.origin])}</span>{/if}
              {#if c.unmeasured.length > 0}<span class="open">{t('components.notMeasured')}</span>{/if}
            </li>
          {/each}
        </ul>
      {/if}
    {/each}
  </div>
  <div class="form" role="group" aria-labelledby="component-title">
    <div class="head">
      <h4 id="component-title">{title || (shown ? titleOf(shown.id) : t('components.new'))}</h4>
      {#if shown}<span class="badge">{t(ORIGINS[shown.origin])}</span>{/if}
    </div>
    {#if shown?.error}
      <p class="bad" role="alert">{t('components.unreadable', { detail: shown.error })}</p>
    {:else if shown}
      {#if shown.unmeasured.length > 0}
        <p class="open" role="note">{unmeasuredText(shown.unmeasured)}</p>
      {:else}
        <p class="note">{t('components.allMeasured')}</p>
      {/if}
    {/if}

    {@render input('maker', t('components.maker'), form.maker, (v) => edit((f) => (f.maker = v)), null, false)}
    {@render input('model', t('components.model'), form.model, (v) => edit((f) => (f.model = v)), null, false)}
    {@render choice(
      'category',
      t('components.category'),
      form.category,
      CATEGORIES.map((c) => ({ value: c, label: t(`components.category.${c}`) })),
      (v) => edit((f) => (f.category = v as ComponentForm['category'])),
    )}

    {#if checked.groups.envelope}<ComponentDrawing spec={{ ...checked.groups, envelope: checked.groups.envelope }} />{/if}
    <p class="note">{t('components.frame')}</p>

    {#each GROUPS as group (group)}
      <h5 id={`component-group-${group}`}>{t(`components.group.${group}`)}</h5>
      <div class="group" role="group" aria-labelledby={`component-group-${group}`}>
        {#if group !== 'envelope'}
          {@render choice(
            `${group}.presence`,
            t('components.presence'),
            form.presence[group],
            presences(group).map((p) => ({ value: p, label: t(`components.presence.${p}`) })),
            (v) => setPresence(group, v as Presence),
          )}
        {/if}
        {#if form.presence[group] === 'known'}
          {#if group === 'mount'}
            {#each form.holes as row, i (i)}
              <div class="row" role="group" aria-label={t('components.holes.row', { count: String(i + 1) })}>
                {@render choice(
                  `mount.${i}.thread`,
                  t('components.holes.thread'),
                  row.thread,
                  THREADS.map((thread) => ({ value: thread, label: thread })),
                  (v) => edit((f) => (f.holes[i]!.thread = v)),
                )}
                {@render choice(
                  `mount.${i}.kind`,
                  t('components.holes.kind'),
                  row.kind,
                  (['threaded', 'plain'] as const).map((k) => ({ value: k, label: t(`components.holes.${k}`) })),
                  (v) => edit((f) => (f.holes[i]!.kind = v as typeof row.kind)),
                )}
                {@render choice(
                  `mount.${i}.layout`,
                  t('components.holes.layout'),
                  row.layout,
                  (['circle', 'grid'] as const).map((l) => ({ value: l, label: t(`components.holes.layout.${l}`) })),
                  (v) => edit((f) => (f.holes[i]!.layout = v as typeof row.layout)),
                )}
                {#each numbersOf(row) as { key } (key)}
                  {@render input(
                    `mount.${i}.${key}`,
                    t(HOLES_LABELS[key]),
                    row[key],
                    (v) => edit((f) => (f.holes[i]![key] = v)),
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
                  (v) => edit((f) => (f.zones[i]!.zone = v as typeof row.zone)),
                )}
                {@render choice(
                  `keep_out.${i}.side`,
                  t('components.zones.side'),
                  row.side,
                  ZONE_SIDES.map((s) => ({ value: s, label: t(`components.side.${s}`) })),
                  (v) => edit((f) => (f.zones[i]!.side = v as typeof row.side)),
                )}
                {@render input(
                  `keep_out.${i}.reach_mm`,
                  t('components.zones.reach'),
                  row.reach_mm,
                  (v) => edit((f) => (f.zones[i]!.reach_mm = v)),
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
                  (v) => edit((f) => (f.text[name] = v)),
                )}
              {:else}
                {@render input(
                  name,
                  t(field.label),
                  form.text[name] ?? '',
                  (v) => edit((f) => (f.text[name] = v)),
                  field.unit,
                )}
              {/if}
            {/each}
          {/if}
          {@render provenance(group)}
        {/if}
      </div>
    {/each}

    <h5>{t('components.group.more')}</h5>
    {@render input('price.amount', t('components.price'), form.amount, (v) => edit((f) => (f.amount = v)), null)}
    {@render input('price.currency', t('components.currency'), form.currency, (v) => edit((f) => (f.currency = v)), null, false)}
    {@render input('note', t('components.note'), form.note, (v) => edit((f) => (f.note = v)), null, false)}
    {@render input('license', t('components.license'), form.license, (v) => edit((f) => (f.license = v)), null, false)}

    {#if bad.size > 0}
      <p class="bad" role="alert">{t(reason)}</p>
    {/if}
    {#if refused}
      <p class="bad" role="alert">{failureMessage(refused.code)} {refused.detail}</p>
    {/if}
    {#if asking}
      <div class="ask" role="group" aria-labelledby="component-ask">
        <p id="component-ask">{t(asking === 'delete' ? 'components.askDelete' : 'components.askRestore', named())}</p>
        <ActionButton id="components.confirm" variant="text" />
        <ActionButton id="components.cancel" variant="text" />
      </div>
    {/if}
    <div class="buttons">
      {#if shown?.origin === 'edited'}<ActionButton id="components.restore" variant="text" />{/if}
      {#if shown?.origin === 'added'}<ActionButton id="components.delete" variant="text" />{/if}
      <span class="spacer"></span>
      {#if shown}<ActionButton id="components.copy" variant="text" />{/if}
      <ActionButton id="components.save" variant="text" />
    </div>
  </div>
</div>

<style>
  .note {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
  }
  .about {
    margin-bottom: 12px;
  }
  .bad {
    color: var(--bad);
  }
  p.bad {
    margin: 0 0 8px;
  }
  .components {
    display: flex;
    gap: 16px;
    align-items: flex-start;
  }
  .side {
    width: 160px;
    flex: none;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .side h4 {
    margin: 8px 0 0;
    font-size: 11px;
    font-weight: 600;
    color: var(--muted);
  }
  .list {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .list li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0 4px;
  }
  .side :global(.tb) {
    flex: 1 1 100%;
    height: auto;
    min-height: 28px;
    justify-content: flex-start;
    text-align: left;
    white-space: normal;
    overflow-wrap: anywhere;
    color: var(--muted);
  }
  .side :global(.tb[aria-pressed='true']) {
    color: var(--text);
    background: var(--sunken);
  }
  .open {
    margin: 0;
    font-size: 11px;
    color: var(--warn);
  }
  .list .open,
  .list .badge {
    margin-left: 10px;
  }
  .form {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 12px 14px;
    border: 1px solid var(--border);
    border-radius: 10px;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .head h4 {
    margin: 0;
    font-size: 13px;
    overflow-wrap: anywhere;
  }
  h5 {
    margin: 8px 0 0;
    font-size: 12px;
    font-weight: 600;
  }
  .group,
  .row {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .row {
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--sunken);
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
    gap: 10px;
  }
  .field > label {
    width: 150px;
    flex: none;
    color: var(--muted);
  }
  /* A name or a choice needs the room more than its label does. */
  .field.wide > label {
    width: 84px;
  }
  .field input,
  .field select {
    flex: 1;
    min-width: 0;
  }
  .field input[inputmode='decimal'] {
    flex: 0 1 120px;
    font-variant-numeric: tabular-nums;
  }
  .field input.bad {
    outline: 1px solid var(--bad);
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
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--sunken);
  }
  .ask p {
    flex: 1;
    margin: 0;
  }
  .buttons {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 8px;
  }
  .buttons :global(.tb),
  .ask :global(.tb) {
    white-space: nowrap;
  }
  .spacer {
    flex: 1;
  }
</style>
