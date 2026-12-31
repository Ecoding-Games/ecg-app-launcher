<script lang="ts">
  import { avatars } from "./avatars";

  let { id }: { id: string | null } = $props();
  const drawing = $derived(id ? avatars[id] : undefined);
</script>

<span class={["avatar", { none: !drawing }]} style:--hue={drawing?.hue ?? 0} aria-hidden="true">
  {#if drawing}<svg viewBox="0 0 24 24"><path d={drawing.path} /></svg>{/if}
</span>
