<script lang="ts">
  import { onMount } from "svelte";
  import { fade } from "svelte/transition";
  import Account from "./Account.svelte";
  import * as api from "./api";
  import TitleBar from "./TitleBar.svelte";
  import { hueFromCover, hueFromId } from "./mood";

  let games = $state<api.Game[]>([]);
  let selectedId = $state<string | null>(null);
  let offline = $state(false);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let working = $state<{ id: string; done: number; total: number } | null>(null);
  let confirming = $state(false);
  let discord = $state<boolean | null>(null);
  let update = $state<Awaited<ReturnType<typeof api.launcherUpdate>>>(null);

  const game = $derived(games.find((g) => g.id === selectedId) ?? games[0]);
  const busy = $derived(working !== null && working.id === game?.id);
  const percent = $derived(
    working && working.total > 0 ? Math.floor((working.done / working.total) * 100) : 0,
  );

  /** Descarga completa: falta que Android termine o que el jugador confirme. */
  const installing = $derived(
    api.android && working !== null && working.total > 0 && working.done >= working.total,
  );

  let updating = $state(false);
  const idle = $derived(working === null && !offline && !updating);
  const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;

  let coverHues = $state<Record<string, number>>({});
  const hue = $derived(game ? (coverHues[game.id] ?? hueFromId(game.id)) : 280);

  $effect(() => {
    const { id, cover } = game ?? {};
    if (!id || !cover) return;
    hueFromCover(cover).then(
      (found) => found !== null && (coverHues[id] = found),
      (e) => console.error("No se pudo leer el color de la portada", e),
    );
  });

  onMount(() => {
    const listeners = [
      api.onProgress((p) => {
        if (working?.id === p.id) working = p;
      }),
      api.onExit(() => void refresh()),
    ];
    void refresh();
    void findUpdate();
    void attempt(async () => void (discord = await api.discordVisible()));
    // Al volver a eGames, el jugador pudo haber quitado un juego desde el teléfono.
    const resumed = () => {
      if (!api.android || document.hidden || working !== null || updating) return;
      void refresh();
      void findUpdate();
    };
    document.addEventListener("visibilitychange", resumed);
    return () => {
      document.removeEventListener("visibilitychange", resumed);
      listeners.forEach((l) => void l.then((stop) => stop()));
    };
  });

  async function refresh() {
    loading = true;
    await attempt(async () => {
      const result = await api.library();
      games = result.games;
      offline = result.offline;
    });
    loading = false;
  }

  async function findUpdate() {
    try {
      update = await api.launcherUpdate();
    } catch (e) {
      console.error("No se pudo buscar la actualización del launcher", e);
    }
  }

  async function applyUpdate() {
    updating = true;
    await attempt(update!.apply);
    updating = false;
  }

  async function attempt(action: () => Promise<void>) {
    error = null;
    try {
      await action();
    } catch (e) {
      error = String(e);
    }
  }

  async function install(id: string) {
    working = { id, done: 0, total: 0 };
    await attempt(() => api.install(id));
    const failure = error;
    working = null;
    await refresh();
    error ??= failure;
  }

  async function uninstall(id: string) {
    confirming = false;
    await attempt(() => api.uninstall(id));
    const failure = error;
    await refresh();
    error ??= failure;
  }

  async function play(id: string) {
    await attempt(async () => {
      await api.launch(id);
      const started = games.find((g) => g.id === id);
      // Android no avisa cuándo se cierra el juego.
      if (started && !api.android) started.running = true;
    });
  }

  async function showInDiscord(visible: boolean) {
    const before = discord;
    discord = visible;
    await attempt(async () => {
      try {
        await api.setDiscordVisible(visible);
      } catch (e) {
        discord = before;
        throw e;
      }
    });
  }

  function select(id: string) {
    selectedId = id;
    confirming = false;
  }

  const megabytes = (bytes: number) =>
    (bytes / 1e6).toLocaleString("es", { maximumFractionDigits: 1 });

  function status(g: api.Game) {
    if (working?.id === g.id) return "Descargando";
    if (g.running) return "Jugando";
    if (g.updateAvailable) return "Actualización disponible";
    if (g.installed) return "Instalado";
    return g.version ? "Sin instalar" : "No disponible";
  }
</script>

<div class="shell" style:--hue={hue}>
  {#key game?.id}
    <div class={["scene", { still: game?.running }]} transition:fade={{ duration: calm ? 0 : 450 }} aria-hidden="true">
      {#if game?.cover}
        <img class="glow" src={game.cover} alt="" />
        <div class="art"><img src={game.cover} alt="" /></div>
      {/if}
    </div>
  {/key}

  <TitleBar>
    {#if offline}<span class="offline">Sin conexión</span>{/if}
    {#if discord !== null}
      <button class="quiet switch" role="switch" aria-checked={discord} onclick={() => showInDiscord(!discord)}>
        Mostrar en Discord
      </button>
    {/if}
    <button class="quiet" onclick={refresh} disabled={loading || working !== null || updating}>
      {loading ? "Buscando…" : "Buscar actualizaciones"}
    </button>
    <Account />
  </TitleBar>

  <main>
    <div class="notices">
      {#if update}
        <p class="notice">
          {#if api.android}
            Hay una versión nueva de eGames, la {update.version}. Se cerrará al actualizarse: vuelve a abrirlo.
          {:else}
            eGames {update.version} está listo.
          {/if}
          <button onclick={applyUpdate} disabled={working !== null || updating}>
            {updating ? "Actualizando…" : api.android ? "Actualizar" : "Reiniciar y actualizar"}
          </button>
        </p>
      {/if}
      {#if error}<p class="notice bad" role="alert">{error}</p>{/if}
    </div>

    {#if game}
      {#key game.id}
        <article>
          <div class="pitch">
            <h2 class={{ long: game.name.length > 12 }}>{game.name}</h2>
            <p class="description">{game.description}</p>

            <div class="actions">
              {#if busy && working}
                <div
                  class="cta loading"
                  role="progressbar"
                  aria-label="Descargando {game.name}"
                  aria-valuemin="0"
                  aria-valuemax="100"
                  aria-valuenow={working.total ? percent : undefined}
                  style:--done="{percent}%"
                >
                  <strong>{installing ? "Instalando…" : working.total ? `${percent} %` : "Preparando…"}</strong>
                  {#if working.total && !installing}
                    <small>{megabytes(working.done)} de {megabytes(working.total)} MB</small>
                  {/if}
                </div>
              {:else if game.running}
                <div class="cta playing"><strong>Jugando</strong></div>
              {:else if game.updateAvailable}
                <button class="cta" onclick={() => install(game.id)} disabled={!idle}>
                  <strong>Actualizar</strong>
                </button>
                <button class="alt" onclick={() => play(game.id)}>Jugar la {game.installed}</button>
              {:else if game.installed}
                <button class="cta" onclick={() => play(game.id)}><strong>Jugar</strong></button>
              {:else if game.version}
                <button class="cta" onclick={() => install(game.id)} disabled={!idle}>
                  <strong>Instalar</strong>
                </button>
              {:else}
                <p>Este juego todavía no está disponible para tu sistema.</p>
              {/if}
            </div>

            <div class="manage">
              {#if game.installed && !busy && !game.running}
                {#if confirming}
                  <span>
                    {api.android
                      ? "¿Desinstalar? También se borrarán tus partidas."
                      : "¿Desinstalar? Tus partidas se conservan."}
                  </span>
                  <button class="quiet" onclick={() => uninstall(game.id)}>Sí, desinstalar</button>
                  <button class="quiet" onclick={() => (confirming = false)}>Cancelar</button>
                {:else}
                  <span>Versión {game.installed}</span>
                  {#if !game.updateAvailable && game.version}
                    <button class="quiet" onclick={() => install(game.id)} disabled={!idle}>Reparar</button>
                  {/if}
                  <button class="quiet" onclick={() => (confirming = true)} disabled={working !== null}>
                    Desinstalar
                  </button>
                {/if}
              {/if}
            </div>
          </div>

          {#if game.version && game.notes}
            <section class="news">
              <h3>Novedades de la {game.version}</h3>
              <p>{game.notes}</p>
            </section>
          {/if}
        </article>
      {/key}
    {:else if !loading && !error}
      <p class="empty">Todavía no hay juegos publicados.</p>
    {/if}
  </main>

  {#if games.length > 1}
    <nav aria-label="Juegos">
      {#each games as g (g.id)}
        <button
          class={["tile", { fresh: g.updateAvailable }]}
          aria-current={g.id === game?.id ? "true" : undefined}
          style:--hue={coverHues[g.id] ?? hueFromId(g.id)}
          onclick={() => select(g.id)}
        >
          <span class={["thumb", { absent: !g.installed }]}>
            {#if g.cover}<img src={g.cover} alt="" />{:else}<b aria-hidden="true">{g.name[0]}</b>{/if}
            {#if working?.id === g.id}<i style:width="{percent}%"></i>{/if}
          </span>
          <strong>{g.name}</strong>
          <small>{status(g)}</small>
        </button>
      {/each}
    </nav>
  {/if}
</div>
