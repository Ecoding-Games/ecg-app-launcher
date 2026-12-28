<script lang="ts">
  import { onMount } from "svelte";
  import * as api from "./api";

  let games = $state<api.Game[]>([]);
  let selectedId = $state<string | null>(null);
  let offline = $state(false);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let working = $state<{ id: string; done: number; total: number } | null>(null);
  let confirming = $state(false);
  let update = $state<Awaited<ReturnType<typeof api.launcherUpdate>>>(null);

  const game = $derived(games.find((g) => g.id === selectedId) ?? games[0]);
  const busy = $derived(working !== null && working.id === game?.id);
  const percent = $derived(
    working && working.total > 0 ? Math.floor((working.done / working.total) * 100) : 0,
  );

  onMount(() => {
    const listeners = [
      api.onProgress((p) => {
        if (working?.id === p.id) working = p;
      }),
      api.onExit(() => void refresh()),
    ];
    void refresh();
    api.launcherUpdate().then(
      (found) => (update = found),
      (e) => console.error("No se pudo buscar la actualización del launcher", e),
    );
    return () => listeners.forEach((l) => void l.then((stop) => stop()));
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
      if (started) started.running = true;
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

<aside>
  <h1>eGames</h1>
  <nav aria-label="Juegos">
    {#each games as g (g.id)}
      <button
        class="entry"
        aria-current={g.id === game?.id ? "true" : undefined}
        onclick={() => select(g.id)}
      >
        {#if g.cover}<img src={g.cover} alt="" />{:else}<span class="blank"></span>{/if}
        <span><strong>{g.name}</strong><small>{status(g)}</small></span>
      </button>
    {/each}
  </nav>
  <button class="quiet" onclick={refresh} disabled={loading || working !== null}>
    {loading ? "Buscando…" : "Buscar actualizaciones"}
  </button>
</aside>

<main>
  {#if update}
    <p class="notice">
      Hay una versión nueva del launcher ({update.version}).
      <button onclick={() => attempt(update!.apply)} disabled={working !== null}>
        Reiniciar y actualizar
      </button>
    </p>
  {/if}
  {#if offline}
    <p class="notice">Sin conexión. Puedes jugar lo que ya tienes instalado.</p>
  {/if}
  {#if error}
    <p class="notice bad" role="alert">{error}</p>
  {/if}

  {#if game}
    <article>
      {#if game.cover}<img class="cover" src={game.cover} alt="" />{/if}
      <h2>{game.name}</h2>
      <p class="description">{game.description}</p>

      <div class="actions">
        {#if busy && working}
          <div class="progress">
            <progress max="100" value={working.total ? percent : undefined}>{percent}%</progress>
            <span>
              {#if working.total}
                {megabytes(working.done)} de {megabytes(working.total)} MB
              {:else}
                Preparando…
              {/if}
            </span>
          </div>
        {:else if game.running}
          <button class="primary" disabled>Jugando</button>
        {:else if game.updateAvailable}
          <button class="primary" onclick={() => install(game.id)} disabled={working !== null || offline}>
            Actualizar a {game.version}
          </button>
          <button onclick={() => play(game.id)}>Jugar {game.installed}</button>
        {:else if game.installed}
          <button class="primary" onclick={() => play(game.id)}>Jugar</button>
        {:else if game.version}
          <button class="primary" onclick={() => install(game.id)} disabled={working !== null || offline}>
            Instalar
          </button>
        {:else}
          <p>Este juego todavía no está disponible para tu sistema.</p>
        {/if}
      </div>

      {#if game.version && game.notes}
        <h3>Novedades de la versión {game.version}</h3>
        <p class="notes">{game.notes}</p>
      {/if}

      {#if game.installed && !busy && !game.running}
        <footer>
          <span>Versión instalada: {game.installed}</span>
          {#if confirming}
            <span>¿Desinstalar? Tus partidas se conservan.</span>
            <button class="quiet" onclick={() => uninstall(game.id)}>Sí, desinstalar</button>
            <button class="quiet" onclick={() => (confirming = false)}>Cancelar</button>
          {:else}
            {#if !game.updateAvailable && game.version}
              <button class="quiet" onclick={() => install(game.id)} disabled={working !== null || offline}>
                Reparar
              </button>
            {/if}
            <button class="quiet" onclick={() => (confirming = true)} disabled={working !== null}>
              Desinstalar
            </button>
          {/if}
        </footer>
      {/if}
    </article>
  {:else if !loading && !error}
    <p>Todavía no hay juegos publicados.</p>
  {/if}
</main>
