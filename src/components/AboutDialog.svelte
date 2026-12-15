<script lang="ts">
  import { onMount } from "svelte";
  import { getVersion } from "@tauri-apps/api/app";
  import { open } from "@tauri-apps/plugin-shell";
  import { fade, scale } from "svelte/transition";
  import iconUrl from "../../src-tauri/icons/128x128.png";
  import { t } from "../lib/settings";

  export let onClose: () => void;

  let version = "";
  let closeButton: HTMLButtonElement;

  onMount(async () => {
    closeButton?.focus();
    try {
      version = await getVersion();
    } catch {
      version = "";
    }
  });
</script>

<div
  class="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4"
  role="button"
  tabindex="-1"
  transition:fade|global={{ duration: 120 }}
  on:click={onClose}
  on:keydown={(e) => {
    if (e.key === "Escape" || (e.key === "Enter" && e.target === e.currentTarget)) onClose();
  }}
>
  <div
    class="flex w-full max-w-[420px] flex-col items-center gap-2 rounded-xl border border-border bg-surface p-6 text-center shadow-2xl"
    role="presentation"
    transition:scale|global={{ duration: 140, start: 0.96 }}
    on:click|stopPropagation
  >
    <img src={iconUrl} alt="Soplos Terminal" class="h-16 w-16 object-contain" />
    <h2 class="mt-1 text-[1.05rem] font-semibold text-text-bright">Soplos Terminal</h2>
    <p class="text-[0.78rem] text-text-muted">{version ? $t.aboutVersion.replace("{version}", version) : ""}</p>
    <p class="mt-1 text-[0.82rem] text-text">{$t.aboutTagline}</p>

    <div class="my-2 w-full border-t border-border"></div>

    <p class="text-[0.75rem] text-text-muted">{$t.aboutCopyright}</p>
    <p class="text-[0.75rem] text-text-muted">{$t.aboutLicense}</p>
    <button class="mt-1 text-[0.8rem] text-primary hover:underline" on:click={() => void open("https://soplos.org").catch(() => {})}>
      soplos.org
    </button>

    <button
      bind:this={closeButton}
      class="mt-4 rounded bg-primary px-6 py-2 text-[0.82rem] font-semibold text-white hover:bg-primary-hover"
      on:click={onClose}
    >
      {$t.close}
    </button>
  </div>
</div>
