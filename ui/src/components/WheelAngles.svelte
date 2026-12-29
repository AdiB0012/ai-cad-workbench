<script lang="ts">
  // How a wheel stands (F-412): camber, toe, caster and king-pin angle where
  // the joints put it now, and how each changes from the lowest to the highest
  // point of the suspension. The core measures them. The slider above moves
  // the dot along the lines.
  import { getContext } from 'svelte';
  import type { LiftTravel } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { angleLine, angleRows, angleText, calledAt } from '../lib/moving';

  let { place, up = 0, way = [] }: { place: string; up?: number; way?: NonNullable<LiftTravel['wheel']>['at'] } = $props();

  const core = getContext<CoreState>('core');
  const [WIDTH, HEIGHT] = [28, 16];
  const now = $derived(core.jointsMoved.wheels?.[place]);
  const rows = $derived(now ? angleRows(now, way) : []);
  const travels = $derived(way.length > 1);
</script>

{#if rows.length > 0}
  <table data-wheel={place}>
    <caption>{t('moving.angles', { wheel: calledAt(place, core.places) })}</caption>
    <thead>
      <tr>
        <td></td>
        <th scope="col">{t('moving.angleNow')}</th>
        {#if travels}
          <th scope="col">{t('moving.angleDown')}</th>
          <td></td>
          <th scope="col">{t('moving.angleUp')}</th>
        {/if}
      </tr>
    </thead>
    <tbody>
      {#each rows as row (row.angle)}
        {@const line = travels ? angleLine(row, up, WIDTH, HEIGHT) : null}
        <tr data-angle={row.angle}>
          <th scope="row" title={t(`moving.angleHint.${row.angle}`)}>{t(`moving.angle.${row.angle}`)}</th>
          <td class="now num">{angleText(row.now)}</td>
          {#if travels}
            <td class="num">{angleText(row.way[0]?.is ?? row.now)}</td>
            <td class="line">
              {#if line}
                <svg viewBox="-4 -4 {WIDTH + 8} {HEIGHT + 8}" width={WIDTH + 8} height={HEIGHT + 8} aria-hidden="true">
                  <polyline points={line.points} />
                  <circle cx={line.dot.x} cy={line.dot.y} r="3" />
                </svg>
              {/if}
            </td>
            <td class="num">{angleText(row.way.at(-1)?.is ?? row.now)}</td>
          {/if}
        </tr>
      {/each}
    </tbody>
  </table>
{/if}

<style>
  table {
    width: 100%;
    margin-top: 8px;
    border-collapse: collapse;
    font-size: 11px;
  }
  caption {
    padding-bottom: 2px;
    text-align: left;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  th,
  td {
    height: 24px;
    padding: 0 0 0 3px;
    font-weight: 400;
    text-align: right;
    white-space: nowrap;
  }
  thead th,
  thead td {
    height: 18px;
    color: var(--muted);
  }
  tbody th {
    padding-left: 0;
    text-align: left;
  }
  .now {
    font-weight: 600;
  }
  .line {
    width: 36px;
  }
  /* The numbers need their room, more of it in a wide font: the line gives way. */
  svg {
    display: block;
    width: 100%;
    min-width: 12px;
  }
  polyline {
    fill: none;
    stroke: var(--edge);
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  circle {
    fill: var(--accent);
    stroke: var(--panel);
    stroke-width: 1.5;
  }
</style>
