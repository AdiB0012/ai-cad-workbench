<script lang="ts">
  // Below an error message: the way to a problem report (NF-16). Its text
  // stands in line with the message's, and quieter.
  import ActionButton from './ActionButton.svelte';
</script>

<div class="report"><ActionButton id="problem.open" variant="text" /></div>

<style>
  .report {
    margin-left: -10px;
    font-size: 12px;
  }
  .report :global(.tb) {
    padding-block: 3px;
    color: var(--muted);
  }
  .report :global(.tb:hover:not(:disabled)) {
    color: var(--text);
  }
</style>
