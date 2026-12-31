# ecg-app-launcher

Launcher de escritorio de Ecoding Games. Instala, actualiza, repara y abre los juegos de la organización.

| Carpeta | Qué contiene |
| --- | --- |
| `app/` | Interfaz (Svelte + TypeScript) y aplicación Tauri (`src-tauri/`) |
| `crates/core/` | Catálogo firmado, descargas e instalación, sin interfaz |
| `crates/account/` | Cuenta de jugador: entrar con Discord, perfil y boletos (solo Windows) |
| `crates/presence/` | Muestra en Discord a qué se juega (solo Windows) |
| `crates/publish/` | Herramienta que agrega juegos al catálogo y lo firma |
| `web/` | Página de descarga; al cambiarla en `main` se publica en https://games.ecoding.pe |

## Cómo funciona

El launcher lee `catalog.json` y verifica su firma. El catálogo apunta a un manifiesto por versión, y el manifiesto lista cada archivo con su hash. Al actualizar, copia los archivos que no cambiaron y descarga solo el resto. La versión nueva se prepara en otra carpeta; si algo falla, la anterior sigue funcionando.

Los archivos publicados se llaman como su hash y van todos en una carpeta plana. Los sirve `https://games.ecoding.pe`, cuyo código está en `ecg-infra-catalog`.

## Desarrollo

Hace falta Rust, Node 22 y, en Windows, las [herramientas de compilación de C++](https://v2.tauri.app/start/prerequisites/).

```sh
cargo run -p publish -- keygen                    # una sola vez; muestra las claves públicas
cargo run -p publish -- add --key-file catalog.key --meta ../mi-juego/launcher.json \
  --version 1.0.0 --build ../mi-juego/build/windows --executable juego.exe
npx serve -l 8800 dist                            # sirve el catálogo de prueba

cd app && npm install
CATALOG_PUBLIC_KEY=<clave pública> npm run tauri dev
```

En PowerShell, define la variable antes: `$env:CATALOG_PUBLIC_KEY = "<clave pública>"`.

Para probar «Jugando a…» en Discord, define también `DISCORD_APP_ID` con el Application ID de eGames. Sin él, la opción no aparece. Para las cuentas de jugador, define `ACCOUNTS_URL` con la dirección del servicio.

Pruebas: `cargo test --workspace` y `npm run check` dentro de `app/`.

## Preparar un juego

1. Agrega `launcher.json` a la raíz del proyecto Godot:

   ```json
   { "id": "mi-juego", "name": "Mi juego", "description": "…", "cover": "cover.png" }
   ```

   El `id` no se cambia después de publicar.
   La portada llena la ventana del launcher: usa 2560 × 1100 px, con lo importante lejos del borde inferior, que se funde con el fondo.
2. En la exportación de Windows, desactiva **Embed PCK** y fija **File Version** y **Product Version** en `1.0.0.0`. Si se dejan vacíos, Godot escribe la versión del proyecto en el `.exe` y cada actualización vuelve a descargar unos 100 MB del motor. Con esto solo cambia el `.pck`.
3. Fija `application/config/custom_user_dir_name` antes de la primera versión, para que las partidas no cambien de carpeta.

4. Para que Discord muestre su imagen, sube una cuadrada de 1024 × 1024 px en el [portal de Discord](https://discord.com/developers/applications), aplicación **eGames**, **Rich Presence → Art Assets**. Se llama como el `id`, con `_` en lugar de `-`: `mi_juego`.

Para volver a una versión anterior: `publish channel --game mi-juego --version 1.0.0`.

## Publicar el launcher

Al subir una etiqueta `v0.2.0`, el flujo **Publicar launcher** compila el instalador y lo sube a `https://games.ecoding.pe`. Los jugadores lo descargan de `https://games.ecoding.pe/download`, y los launchers instalados se actualizan solos. Configura antes, en *Settings → Secrets and variables → Actions*:

| Nombre | Tipo | Valor |
| --- | --- | --- |
| `CATALOG_PUBLIC_KEY` | variable | La que muestra `publish keygen` |
| `R2_ACCOUNT_ID` | variable | Identificador de la cuenta de Cloudflare |
| `R2_ACCESS_KEY_ID` y `R2_SECRET_ACCESS_KEY` | secretos | Los del mismo token de R2 que usa `ecg-infra-catalog` |
| `UPDATER_PUBLIC_KEY` | variable | La que muestra `publish keygen` |
| `TAURI_SIGNING_PRIVATE_KEY` | secreto | Contenido de `launcher.key` |

Guarda copia de las dos claves privadas fuera de GitHub. Si se pierden, los launchers ya instalados no podrán recibir actualizaciones.
