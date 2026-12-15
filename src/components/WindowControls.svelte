<script lang="ts">
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import Minus from "lucide-svelte/icons/minus";
  import Square from "lucide-svelte/icons/square";
  import Copy from "lucide-svelte/icons/copy";
  import X from "lucide-svelte/icons/x";
  import { maximized } from "../lib/window";
  import { t } from "../lib/settings";

  // The buttons of the window when the system draws no frame: minimize,
  // maximize or restore, and close. Same look as the other Soplos apps.
  const win = getCurrentWindow();

  const button = "grid h-[22px] w-8 place-items-center rounded text-text-muted transition-colors";
</script>

<div class="flex items-center gap-0.5">
  <button class="{button} hover:bg-primary/15 hover:text-primary" title={$t.minimize} aria-label={$t.minimize} on:click={() => win.minimize()}>
    <Minus size={14} />
  </button>
  <button
    class="{button} hover:bg-primary/15 hover:text-primary"
    title={$maximized ? $t.restore : $t.maximize}
    aria-label={$maximized ? $t.restore : $t.maximize}
    on:click={() => win.toggleMaximize()}
  >
    {#if $maximized}<Copy size={11} />{:else}<Square size={11} />{/if}
  </button>
  <button class="{button} hover:bg-danger hover:text-white" title={$t.close} aria-label={$t.close} on:click={() => win.close()}>
    <X size={14} />
  </button>
</div>
