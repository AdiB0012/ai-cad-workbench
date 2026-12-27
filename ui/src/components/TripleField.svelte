<script lang="ts">
  // Quantities along X, Y and Z, or along X and Y where `values` holds two, as
  // the forms of Assemble mode ask them: each a number or an expression (F-102).
  import { t } from '../lib/i18n/index.svelte';

  let { name, unit, values = $bindable() }: { name: string; unit: 'mm' | '°'; values: string[] } = $props();
</script>

<div class="field triple" role="group" aria-label={name}>
  <span>{name}</span>
  <div class="values">
    {#each ['X', 'Y', 'Z'].slice(0, values.length) as axis, i (axis)}
      <label class="one">
        <span class="axis" aria-hidden="true">{axis}</span>
        <input
          type="text"
          spellcheck="false"
          autocomplete="off"
          aria-label={t('layout.field', { field: name, axis })}
          title={t('layout.quantityTitle', { unit })}
          value={values[i]}
          oninput={(event) => (values = values.map((was, j) => (j === i ? event.currentTarget.value : was)))}
        />
        <span class="unit" aria-hidden="true">{unit}</span>
      </label>
    {/each}
  </div>
</div>

<style>
  /* Its name above them, so an expression has room in a narrow panel. */
  .triple {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .one {
    display: flex;
    align-items: center;
    gap: 5px;
  }
  .axis,
  .unit {
    flex: none;
    width: 10px;
    font-size: 12px;
    color: var(--muted);
  }
  .unit {
    width: 18px;
  }
</style>
