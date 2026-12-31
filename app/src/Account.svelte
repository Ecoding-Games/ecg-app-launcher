<script lang="ts">
  import { onMount } from "svelte";
  import * as api from "./api";
  import Avatar from "./Avatar.svelte";
  import { avatars } from "./avatars";

  const discord =
    "M20.317 4.3698a19.7913 19.7913 0 00-4.8851-1.5152.0741.0741 0 00-.0785.0371c-.211.3753-.4447.8648-.6083 1.2495-1.8447-.2762-3.68-.2762-5.4868 0-.1636-.3933-.4058-.8742-.6177-1.2495a.077.077 0 00-.0785-.037 19.7363 19.7363 0 00-4.8852 1.515.0699.0699 0 00-.0321.0277C.5334 9.0458-.319 13.5799.0992 18.0578a.0824.0824 0 00.0312.0561c2.0528 1.5076 4.0413 2.4228 5.9929 3.0294a.0777.0777 0 00.0842-.0276c.4616-.6304.8731-1.2952 1.226-1.9942a.076.076 0 00-.0416-.1057c-.6528-.2476-1.2743-.5495-1.8722-.8923a.077.077 0 01-.0076-.1277c.1258-.0943.2517-.1923.3718-.2914a.0743.0743 0 01.0776-.0105c3.9278 1.7933 8.18 1.7933 12.0614 0a.0739.0739 0 01.0785.0095c.1202.099.246.1981.3728.2924a.077.077 0 01-.0066.1276 12.2986 12.2986 0 01-1.873.8914.0766.0766 0 00-.0407.1067c.3604.698.7719 1.3628 1.225 1.9932a.076.076 0 00.0842.0286c1.961-.6067 3.9495-1.5219 6.0023-3.0294a.077.077 0 00.0313-.0552c.5004-5.177-.8382-9.6739-3.5485-13.6604a.061.061 0 00-.0312-.0286zM8.02 15.3312c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9555-2.4189 2.157-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.9555 2.4189-2.1569 2.4189zm7.9748 0c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9554-2.4189 2.1569-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.946 2.4189-2.1568 2.4189Z";

  let offered = $state(false);
  let profile = $state<api.Profile | null>(null);
  let dialog: HTMLDialogElement;
  let privacy: HTMLDialogElement;

  let nickname = $state("");
  let avatar = $state("estrella");
  let step = $state<"idle" | "browser" | "working">("idle");
  let confirming = $state(false);
  let error = $state<string | null>(null);

  onMount(() => {
    const listeners = [
      api.onAccount((p) => {
        const arrived = step === "browser";
        profile = p;
        if (arrived) step = "idle";
        // Recién llegado: falta el apodo, que es lo que verán los demás.
        if (arrived && p?.nickname) dialog.close();
        else if (arrived) open();
      }),
      api.onAccountError((message) => {
        step = "idle";
        error = message;
        if (!dialog.open) dialog.showModal();
      }),
    ];
    api.account().then(
      (found) => {
        offered = found !== null;
        profile = found?.profile ?? null;
      },
      (e) => console.error("No se pudo leer la cuenta", e),
    );
    return () => listeners.forEach((l) => void l.then((stop) => stop()));
  });

  function open() {
    nickname = profile?.nickname ?? "";
    avatar = profile?.avatar ?? avatar;
    confirming = false;
    error = null;
    if (!dialog.open) dialog.showModal();
  }

  async function run(action: () => Promise<void>) {
    step = "working";
    error = null;
    try {
      await action();
    } catch (e) {
      error = String(e);
    }
    if (step === "working") step = "idle";
  }

  const signIn = () =>
    run(async () => {
      await api.signIn();
      step = "browser";
    });
  const save = () =>
    run(async () => {
      profile = await api.setProfile(nickname, avatar);
      dialog.close();
    });
  const leave = (how: () => Promise<void>) =>
    run(async () => {
      await how();
      profile = null;
      dialog.close();
    });
</script>

{#snippet choose()}
  <fieldset>
    <legend>Avatar</legend>
    {#each Object.entries(avatars) as [id, { label }] (id)}
      <label title={label}>
        <input type="radio" name="avatar" value={id} bind:group={avatar} aria-label={label} />
        <Avatar {id} />
      </label>
    {/each}
  </fieldset>
{/snippet}

{#if offered}
  <button class="quiet player" onclick={open}>
    {#if profile}
      <Avatar id={profile.avatar} />
      {#if profile.nickname}<span>{profile.nickname}<small>#{profile.number}</small></span>{:else}Elige tu apodo{/if}
    {:else}
      Entrar
    {/if}
  </button>
{/if}

<dialog bind:this={dialog} aria-labelledby="account-title">
  <h2 id="account-title">{profile ? "Tu perfil" : "¿Quién vas a ser?"}</h2>
  {#if error}<p class="problem" role="alert">{error}</p>{/if}

  {#if !profile}
    <p>Elige un avatar y ponte un apodo: así te verán en las partidas en línea.</p>
    {@render choose()}
    <button class="discord" onclick={signIn} disabled={step === "working"}>
      <svg viewBox="0 0 24 24" aria-hidden="true"><path d={discord} /></svg>
      {step === "browser" ? "Abrir el navegador otra vez" : "Entrar con Discord"}
    </button>
    <button class="quiet guest" onclick={() => dialog.close()}>Seguir como invitado</button>
    <p class="fine legal">
      Al entrar confirmas que tienes 14 años o más y aceptas el
      <button class="link" onclick={() => privacy.showModal()}>aviso de privacidad</button>.
    </p>
    {#if step === "browser"}<p role="status">Termina en el navegador y volverás aquí.</p>{/if}
  {:else if confirming}
    <p>Se borrarán tu apodo, tu avatar y todo lo que guardamos de ti. No se puede deshacer. Tus juegos y partidas de esta PC se conservan.</p>
    <div class="choices">
      <button class="main" onclick={() => leave(api.deleteAccount)} disabled={step !== "idle"}>Sí, borrar mi cuenta</button>
      <button class="quiet" onclick={() => (confirming = false)}>Cancelar</button>
    </div>
  {:else}
    <form onsubmit={(e) => (e.preventDefault(), void save())}>
      <label>
        Apodo
        <input bind:value={nickname} required minlength="3" maxlength="16" autocomplete="off" spellcheck="false" />
      </label>
      <p class="fine">Le agregamos un número para distinguirte de quien use el mismo.</p>
      {@render choose()}
      <div class="choices">
        <button class="main" disabled={step !== "idle"}>{step === "working" ? "Guardando…" : "Guardar"}</button>
        <button type="button" class="quiet" onclick={() => dialog.close()}>Cancelar</button>
      </div>
    </form>
    <div class="choices away">
      <button class="quiet" onclick={() => leave(api.signOut)} disabled={step !== "idle"}>Cerrar sesión</button>
      <button class="quiet" onclick={() => (confirming = true)} disabled={step !== "idle"}>Borrar mi cuenta</button>
    </div>
    <p class="fine"><button class="link" onclick={() => privacy.showModal()}>Aviso de privacidad</button></p>
  {/if}
</dialog>

<dialog bind:this={privacy} aria-labelledby="privacy-title">
  <h2 id="privacy-title">Tus datos</h2>
  <p>Guardamos tu apodo, tu avatar, tu identificador de Discord y cuándo entras. Solo sirven para reconocerte y mostrar tu apodo en las partidas.</p>
  <p>No vemos tu correo ni tus mensajes, y no vendemos tus datos.</p>
  <p>Puedes borrar tu cuenta cuando quieras desde tu perfil. Si pasas dos años sin abrir eGames, se borra sola.</p>
  <p>Cualquier duda, escribe a Ecoding: hola@ecoding.pe</p>
  <div class="choices"><button class="main" onclick={() => privacy.close()}>Entendido</button></div>
</dialog>
