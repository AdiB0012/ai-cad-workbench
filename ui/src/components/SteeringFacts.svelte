<script lang="ts">
  // What a steering comes to (F-412): its picture from above at full lock,
  // and its lengths and turns, as the core worked them out.
  import type { SteeringMeasure } from '../lib/core';
  import { t } from '../lib/i18n/index.svelte';
  import { steeringFacts } from '../lib/steering';
  import SteeringPicture from './SteeringPicture.svelte';

  let { measure }: { measure: SteeringMeasure } = $props();
</script>

<SteeringPicture {measure} />
<dl>
  {#each steeringFacts(measure) as { id, name, is } (id)}
    <div data-fact={id}>
      <dt>{name}</dt>
      <dd>{is}</dd>
    </div>
  {/each}
</dl>

<style>
  dl {
    margin: 4px 0 8px;
    font-size: 12px;
  }
  div {
    display: grid;
    grid-template-columns: 76px minmax(0, 1fr);
    gap: 8px;
    padding: 2px 0;
  }
  dt {
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  dd {
    margin: 0;
    font-variant-numeric: tabular-nums;
    overflow-wrap: anywhere;
  }
</style>
