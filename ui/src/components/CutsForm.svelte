<script lang="ts">
  // The form that moves the cuts of a part that prints in pieces, or cuts it
  // for the first time where the user wants (F-803, F-804, F-507;
  // docs/architecture.md, "Split parts"). It starts with the cuts the part
  // has, or else with the ones the app proposes. The view shows the pieces
  // meanwhile, with each cut as a plane that can be dragged. It makes the
  // same call as the AI (AC-23).
  import { getContext, onMount, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { Axis3, PartView, SplitMeasure } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import type { Apart } from '../lib/joints/choice';
  import { addCut, cutsCall, jointsAt, middle, MOST_CUTS, placesOf, planeOf, proposed, reach, removeCut, rowsOf, turnCut, withoutJoints, type CutRow, type PartBox } from '../lib/menu/cuts';
  import { Draft } from '../lib/menu/draft.svelte';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import { partName } from '../lib/names.svelte';
  import { buyLines, fitsOnce } from '../lib/split-text';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import CutCard from './CutCard.svelte';
  import Icon from './Icon.svelte';
  import ToolAnswer from './ToolAnswer.svelte';
  import ToolPanel from './ToolPanel.svelte';

  let { part, box }: { part: PartView; /** The box round the whole part, or `null` until it is drawn. */ box: PartBox | null } = $props();

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');
  const view = getContext<View>('view');

  /** The cuts once the user changed them. */
  let typed = $state.raw<CutRow[] | null>(null);
  /** The cuts the app found, for a part that is not cut yet. */
  let found = $state.raw<CutRow[]>([]);
  /** The last split that worked: the pieces the view shows. */
  let made = $state.raw<SplitMeasure | null>(null);
  let picked = $state<string | null>(null);
  let foot = $state(0);

  const own = $derived(rowsOf(part.cuts ?? []));
  const rows = $derived(typed ?? (own.length > 0 ? own : found));
  const parameters = $derived(core.parameters.map(({ name }) => name));
  const call = $derived.by(() => {
    // Until the user changes something, the app looks for the cuts itself.
    if (typed === null && own.length === 0) return { tool: 'split_part', input: { part: part.id } };
    if (rows.length === 0 && own.length === 0) return null;
    return cutsCall(part.id, rows, parameters);
  });
  const draft = new Draft(core, menu, () => call && [call]);
  const result = $derived(draft.shown?.result ?? null);
  const places = $derived(placesOf(rows, made, parameters));
  /** How many pieces it comes to, and what to buy: each cut says its joint. */
  const lines = $derived.by(() => {
    if (!result?.ok) return [];
    const { pieces, buy = [] } = result.measure as unknown as SplitMeasure;
    return [t(pieces.length === 0 ? 'cuts.none' : 'cuts.makes', { count: String(pieces.length) }), ...buyLines(buy)];
  });

  $effect(() => {
    if (!result?.ok) return;
    const measure = result.measure as unknown as SplitMeasure;
    made = measure;
    if (untrack(() => typed === null && own.length === 0)) found = proposed(measure);
  });

  /** Whether the form would leave the part as it is. */
  const same = $derived(own.length > 0 && JSON.stringify(rows) === JSON.stringify(own));

  const change = (next: CutRow[]) => (typed = next);
  const set = (id: string, values: Partial<CutRow>) => change(rows.map((row) => (row.id === id ? { ...row, ...values } : row)));

  $effect(() => {
    const shown = box;
    menu.slicing = shown && {
      part: part.id,
      cuts: rows.flatMap((row, i) => {
        const corners = planeOf(row, rows, places, shown);
        return corners ? [{ id: row.id, number: i + 1, across: row.across, at: places.get(row.id)!, corners }] : [];
      }),
      picked,
      reach: (axis) => reach(shown, axis),
      onpick: (id) => (picked = id),
      onmove: (id, at) => set(id, { at: String(at) }),
    };
  });
  onMount(() => () => (menu.slicing = null));

  function turn(row: CutRow, across: Axis3): void {
    if (!box) return;
    const there = rows.flatMap(({ id, across: axis }) => (id !== row.id && axis === across && places.has(id) ? [places.get(id)!] : []));
    change(turnCut(rows, row.id, across, String(middle(box, across, there))));
  }

  function add(): void {
    if (!box) return;
    const next = addCut(rows, places, box);
    change(next);
    picked = next.at(-1)!.id;
  }

  function pickJoint(row: CutRow, number: number): void {
    const plain = cutsCall(part.id, withoutJoints(rows), parameters);
    if (!plain) return;
    menu.cutJoint = {
      number,
      wish: row.joint,
      stands: jointsAt(made, row.id)[0]?.kind ?? null,
      ask: (apart: Apart) => core.splitJoints([plain], part.id, row.id, apart),
      take: (joint) => set(row.id, { joint }),
    };
    view.dialog = 'cutJoint';
  }

  function cancel(): void {
    if (!menu.sending) menu.bar = null;
  }

  async function apply(): Promise<void> {
    const label = rows.length === 0 ? 'edit.unsplit' : own.length === 0 ? 'edit.split' : 'edit.cuts';
    if (!(await draft.send(t(label, { part: part.name })))) return;
    if (rows.length > 0) view.inPieces.add(part.id);
    menu.bar = null;
  }

  $effect.pre(() => {
    const free = () => !menu.sending;
    const removes = [
      actions.register({ id: 'cuts.apply', label: () => 'layout.apply', palette: false, enabled: () => draft.ready && result?.ok === true && !same, run: () => void apply() }),
      actions.register({ id: 'cuts.cancel', label: () => 'form.cancel', palette: false, enabled: free, run: cancel }),
      actions.register({ id: 'cuts.add', label: () => 'cuts.add', palette: false, enabled: () => free() && box !== null && rows.length < MOST_CUTS, run: add }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  onMount(() => untrack(() => view.inPieces.add(part.id)));

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.isComposing && event.target instanceof HTMLInputElement) {
      event.preventDefault();
      actions.run('cuts.apply');
    }
  }
</script>

<ToolPanel title={t('cuts.title', { part: partName(part.id) })} oncancel={cancel}>
  <p class="about">{t(own.length > 0 || typed !== null ? 'cuts.about' : 'cuts.aboutFound')}</p>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="cuts" style:--foot="{foot}px" {onkeydown}>
    {#each rows as row, i (row.id)}
      <CutCard
        {row}
        number={i + 1}
        numberOf={(cut) => rows.findIndex(({ id }) => id === cut) + 1}
        joints={jointsAt(made, row.id)}
        picked={picked === row.id}
        onpick={() => (picked = row.id)}
        onplace={(at) => set(row.id, { at })}
        onturn={(across) => turn(row, across)}
        onjoint={places.has(row.id) ? () => pickJoint(row, i + 1) : null}
        onremove={() => change(removeCut(rows, row.id))}
      />
    {/each}
    <div><ActionButton id="cuts.add" variant="text"><Icon name="plus" size={12} />{t('cuts.add')}</ActionButton></div>
  </div>
  <ToolAnswer {draft} of="cuts" said={fitsOnce} bind:height={foot}>
    {#if lines.length > 0}<div class="said" role="status">{#each lines as line, i (i)}<p>{line}</p>{/each}</div>{:else if result === null && call !== null}<p class="about" role="status">{t('cuts.looking')}</p>{/if}
  </ToolAnswer>
</ToolPanel>

<style>
  .cuts {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .about,
  .said p {
    margin: 0;
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  .about {
    color: var(--muted);
  }
</style>
