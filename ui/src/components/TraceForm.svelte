<script lang="ts">
  // The form that traces an edge of a body on a blueprint (F-700, F-101;
  // docs/architecture.md, "Files brought in"). The view looks straight at
  // the image; a click sets a point, one on a point takes it away. The core
  // works out where the points lie and lays a smooth curve through them,
  // which the view shows at once. When a line is added, the form goes on
  // with the next edge of that image that has none.
  import { getContext, onMount, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { BlueprintView, TraceEdge, TraceView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { Draft } from '../lib/menu/draft.svelte';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import { asText, shownFrom } from '../lib/menu/imports';
  import { clicked, edgeName, edgesOn, inOrder, leastPoints, lineCalls, lineTarget, MOST_POINTS, nextEdge, partFor, startLine, tracesOf, turnsAt, type LineValues, type Px } from '../lib/menu/trace';
  import { partName, readable } from '../lib/names.svelte';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';
  import ToolAnswer from './ToolAnswer.svelte';
  import ToolField from './ToolField.svelte';
  import ToolPanel from './ToolPanel.svelte';

  let {
    laid,
    line,
  }: {
    laid: BlueprintView;
    /** The line to draw anew, or `null` for a new one. */
    line: TraceView | null;
  } = $props();

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');

  const blueprint = untrack(() => laid.id);
  const size_px = $derived(core.imports.files.find((file) => file.file === laid.blueprint.file)?.size_px ?? ([1, 1] as Px));
  /** Where it goes: a part, by its id, or `''` for a new one. */
  let into = $state(untrack(() => line?.part ?? partFor(core.imports.traces, core.partInView)));
  const part = $derived(core.parts.find((p) => p.id === into) ?? null);
  /** The other lines of the part, which say how the body runs. */
  const traces = $derived(tracesOf(core.imports.traces, part?.id ?? null).filter((one) => one.feature !== anew));
  const edges = $derived(edgesOn(laid.blueprint.plane, traces));

  let edge = $state<TraceEdge>(untrack(() => line?.edge ?? 'top'));
  let points = $state.raw<Px[]>([]);
  let typed = $state.raw<Partial<Pick<LineValues, 'id' | 'intent'>>>({});
  /** The line that is drawn anew, by its sketch, or `null` for a new one. */
  let anew = $state<string | null>(null);
  let foot = $state(0);

  untrack(() => begin(line?.edge ?? nextEdge(edges, traces) ?? edges[0]!));

  /** Starts with the edge `wanted`: a line there is on this image, which no body follows yet, shows its points, to change them. */
  function begin(wanted: TraceEdge): void {
    const all = tracesOf(core.imports.traces, part?.id ?? null);
    const asked = line && line.edge === wanted && line.part === part?.id ? all.find((one) => one.feature === line.feature) : undefined;
    const known = asked ?? all.find((one) => one.edge === wanted && one.blueprint === blueprint && one.bodies.length === 0);
    edge = wanted;
    typed = {};
    anew = known?.feature ?? null;
    points = known ? [...known.points_px] : [];
  }

  function goTo(id: string): void {
    const drawn = anew === null ? points : [];
    into = id;
    const [offered, there] = [edgesOn(laid.blueprint.plane, tracesOf(core.imports.traces, id)), tracesOf(core.imports.traces, id)];
    begin(offered.includes(edge) && nextEdge([edge], there) !== null ? edge : (nextEdge(offered, there) ?? offered[0]!));
    // What was clicked for another part stays.
    if (anew === null) points = drawn;
  }

  const target = $derived(lineTarget(part?.id ?? '', core.parts));
  const values = $derived.by((): LineValues => {
    const start = startLine(edge, part?.features ?? [], readable(blueprint));
    const known = part?.features.find((f) => f.id === anew);
    return { ...start, points, ...(known && { id: known.id, intent: known.intent?.text ?? start.intent }), ...typed };
  });
  const draft = new Draft(core, menu, () => lineCalls(values, target, blueprint));
  /** The points along the body, as the core counts them. */
  const ordered = $derived(inOrder(points, edge, laid, traces));
  const wrong = $derived(turnsAt(draft.shown?.result, points, ordered));

  $effect(() => {
    menu.laying = {
      id: blueprint,
      file: laid.blueprint.file,
      size_px,
      from: shownFrom(laid.blueprint),
      points: null,
      line: { part: target.part, feature: values.id.trim() },
      dots: { at: points, wrong },
      onpoint: (px, reach) => (points = clicked(points, px, reach, edge)),
    };
  });

  function cancel(): void {
    if (!menu.sending) menu.bar = null;
  }

  async function apply(): Promise<void> {
    const [at, id] = [target.part, values.id.trim()];
    const changed = anew !== null;
    const label = `${part === null ? t('trace.newPartName') : partName(at)} · ${readable(id)}`;
    if (!(await draft.send(t(changed ? 'edit.trace.change' : 'edit.add', { feature: label })))) return;
    into = at;
    core.select(at, id);
    const there = tracesOf(core.imports.traces, at);
    const next = changed ? null : nextEdge(edgesOn(laid.blueprint.plane, there), there);
    if (next === null) menu.bar = null;
    else begin(next);
  }

  $effect.pre(() => {
    const removes = [
      actions.register({ id: 'trace.apply', label: () => (anew === null ? 'form.add' : 'form.apply'), palette: false, enabled: () => draft.ready, run: () => void apply() }),
      actions.register({ id: 'trace.cancel', label: () => 'form.cancel', palette: false, enabled: () => !menu.sending, run: cancel }),
      actions.register({ id: 'trace.back', label: () => 'trace.back', title: () => 'trace.backTitle', palette: false, enabled: () => points.length > 0, run: () => (points = points.slice(0, -1)) }),
      actions.register({ id: 'trace.clear', label: () => 'trace.clear', title: () => 'trace.clearTitle', palette: false, enabled: () => points.length > 0, run: () => (points = []) }),
      actions.register({
        id: 'trace.middle',
        label: () => 'trace.middle',
        title: () => 'trace.middleTitle',
        palette: false,
        enabled: () => points.length < MOST_POINTS,
        run: () => (points = [...points, [Math.round(size_px[0] / 2), Math.round(size_px[1] / 2)]]),
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  let frame = $state<HTMLElement>();
  onMount(() => {
    frame?.querySelector<HTMLElement>('select')?.focus();
    return () => (menu.laying = null);
  });

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.isComposing && event.target instanceof HTMLInputElement) {
      event.preventDefault();
      actions.run('trace.apply');
    }
  }

  /** Puts the number `text` in place of coordinate `axis` of point `i`, once it is one on the image. */
  function move(i: number, axis: 0 | 1, text: string): void {
    const px = Number(text.trim().replace(',', '.'));
    if (text.trim() === '' || !Number.isFinite(px) || px < 0 || px > size_px[axis]) return;
    points = points.map((at, n) => (n !== i ? at : axis === 0 ? [px, at[1]] : [at[0], px]));
  }
</script>

<ToolPanel title={t(anew === null ? 'trace.title' : 'trace.change')} oncancel={cancel}>
  <p class="about">{t(`trace.about.${edge}`)}</p>
  <!-- Enter in a field sends the form, as its button does. -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="fields" bind:this={frame} style:--foot="{foot}px" {onkeydown}>
    <ToolField name={t('trace.edge')} control="trace-edge">
      <select id="trace-edge" value={edge} disabled={line !== null} onchange={(event) => begin(event.currentTarget.value as TraceEdge)}>
        {#each edges.includes(edge) ? edges : [edge, ...edges] as one (one)}<option value={one}>{t(edgeName(one))}</option>{/each}
      </select>
    </ToolField>
    <ToolField name={t('design.part')} control="trace-part">
      <select id="trace-part" value={part?.id ?? ''} disabled={line !== null} onchange={(event) => goTo(event.currentTarget.value)}>
        {#each core.parts.filter((p) => !p.bought && !p.follows) as { id } (id)}<option value={id}>{partName(id)}</option>{/each}
        <option value="">{t('import.newPart')}</option>
      </select>
    </ToolField>
    <div class="line">
      <p class="now" role="status">{t(points.length < leastPoints(edge) ? 'trace.fewer' : 'trace.count', { count: points.length, least: leastPoints(edge) })}</p>
      <ActionButton id="trace.back" variant="text" />
      <ActionButton id="trace.clear" variant="text" />
    </div>
    <details>
      <summary>{t('trace.points')}</summary>
      <ol aria-label={t('trace.points')}>
        {#each points as at, i (i)}
          {@const n = ordered.indexOf(at) + 1}
          <li class:wrong={wrong.includes(i)}>
            <span class="num">{n}</span>
            {#each ['X', 'Y'] as const as axis, a (axis)}
              <input
                type="text"
                inputmode="decimal"
                spellcheck="false"
                autocomplete="off"
                aria-label={t('trace.pointAt', { n, axis })}
                value={asText(at[a]!)}
                onchange={(event) => {
                  move(i, a as 0 | 1, event.currentTarget.value);
                  // One that is not on the image goes back to what it was.
                  event.currentTarget.value = asText(points[i]![a]!);
                }}
              />
            {/each}
            <button type="button" class="ib" title={t('trace.removePoint', { n })} aria-label={t('trace.removePoint', { n })} onclick={() => (points = points.filter((_, at) => at !== i))}>
              <Icon name="close" size={12} />
            </button>
          </li>
        {/each}
      </ol>
      <ActionButton id="trace.middle" variant="text" />
    </details>
    <details>
      <summary>{t('over.more')}</summary>
      <div class="fields">
        {#each [['id', values.id], ['intent', values.intent]] as const as [field, value] (field)}
          <ToolField name={t(`field.${field}`)} control={`trace-${field}`}>
            <input id={`trace-${field}`} type="text" spellcheck={field === 'intent'} autocomplete="off" disabled={field === 'id' && anew !== null} {value} oninput={(event) => (typed = { ...typed, [field]: event.currentTarget.value })} />
          </ToolField>
        {/each}
      </div>
    </details>
  </div>
  <ToolAnswer {draft} of="trace" bind:height={foot} />
</ToolPanel>

<style>
  .fields {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .about,
  .now {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .line {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px 8px;
  }
  .now {
    flex: 1 1 100%;
    color: var(--text);
  }
  summary {
    color: var(--muted);
    cursor: default;
  }
  details[open] summary {
    margin-bottom: 8px;
  }
  ol {
    list-style: none;
    margin: 0 0 6px;
    padding: 0;
    max-height: 30vh;
    overflow-y: auto;
  }
  li {
    display: grid;
    grid-template-columns: 24px 1fr 1fr 20px;
    align-items: center;
    gap: 6px;
    padding: 2px;
  }
  li input {
    min-width: 0;
  }
  li .num {
    text-align: right;
    font-size: 12px;
    color: var(--muted);
  }
  li.wrong {
    border-radius: 6px;
    background: var(--warn-soft);
  }
</style>
