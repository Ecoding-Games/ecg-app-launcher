<script lang="ts">
  import type { Snippet } from "svelte";
  import { getVersion } from "@tauri-apps/api/app";
  import { onMount } from "svelte";
  import { android, appWindow } from "./api";

  let { children }: { children: Snippet } = $props();
  let maximized = $state(false);
  let version = $state("");

  onMount(() => {
    void getVersion().then((v) => (version = v));
    if (android) return;
    const sync = async () => (maximized = await appWindow.isMaximized());
    void sync();
    const listener = appWindow.onResized(() => void sync());
    return () => void listener.then((stop) => stop());
  });
</script>

<header class="titlebar" data-tauri-drag-region>
  <h1 data-tauri-drag-region>
    <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M4 2.6v14.8c0 .9 1 1.5 1.8 1l12-7.4c.8-.5.8-1.6 0-2l-12-7.4C5 1.1 4 1.7 4 2.6Z" /></svg>
    eGames
    {#if version}<small data-tauri-drag-region>{version}</small>{/if}
  </h1>
  {@render children()}
  {#if !android}
  <div class="window">
    <button aria-label="Minimizar" onclick={() => appWindow.minimize()}>
      <svg viewBox="0 0 10 10" aria-hidden="true"><path d="M0 5h10" /></svg>
    </button>
    <button
      aria-label={maximized ? "Restaurar" : "Maximizar"}
      onclick={() => appWindow.toggleMaximize()}
    >
      <svg viewBox="0 0 10 10" aria-hidden="true">
        <path d={maximized ? "M.5 2.5h7v7h-7zM2.5 2.5v-2h7v7h-2" : "M.5.5h9v9h-9z"} />
      </svg>
    </button>
    <button class="close" aria-label="Cerrar" onclick={() => appWindow.close()}>
      <svg viewBox="0 0 10 10" aria-hidden="true"><path d="M0 0l10 10M10 0L0 10" /></svg>
    </button>
  </div>
  {/if}
</header>
