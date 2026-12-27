<script lang="ts">
  // The tool bar of Analyze mode, with the buttons of the mockup (F-600; spec
  // section 7, "Modes"). Strength is to come and says so.
  import { BAR_TOOLS } from '../lib/bar-tools';
  import { t } from '../lib/i18n/index.svelte';
  import ToolBar from './ToolBar.svelte';
</script>

<ToolBar label={t('analyze.bar')} buttons={BAR_TOOLS.analyze.map((tool) => ({ tool, action: `analyze.${tool}` }))} />
