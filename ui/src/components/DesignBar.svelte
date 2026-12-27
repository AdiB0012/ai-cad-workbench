<script lang="ts">
  // The tool bar of Design mode (docs/architecture.md, "Design tool bar").
  // The form of the button in use is DesignForm.
  import { BAR_TOOLS } from '../lib/bar-tools';
  import { t } from '../lib/i18n/index.svelte';
  import ToolBar from './ToolBar.svelte';
</script>

<ToolBar label={t('design.tools')} buttons={BAR_TOOLS.design.map((tool) => ({ tool, action: `design.${tool}` }))} />
