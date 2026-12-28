# ecg-app-launcher

Launcher de escritorio de Ecoding Games. Instala, actualiza, repara y abre los juegos de la organización.

| Carpeta | Qué contiene |
| --- | --- |
| `app/` | Interfaz (Svelte + TypeScript) y aplicación Tauri (`src-tauri/`) |
| `crates/core/` | Catálogo firmado, descargas e instalación, sin interfaz |
| `crates/publish/` | Herramienta que agrega juegos al catálogo y lo firma |

## Cómo funciona

El launcher lee `catalog.json` y verifica su firma. El catálogo apunta a un manifiesto por versión, y el manifiesto lista cada archivo con su hash. Al actualizar, copia los archivos que no cambiaron y descarga solo el resto. La versión nueva se prepara en otra carpeta; si algo falla, la anterior sigue funcionando.

Los archivos publicados se llaman como su hash y van todos en una carpeta plana. Sirve cualquier servidor estático, incluidos los archivos de un release de GitHub.

## Desarrollo

Hace falta Rust, Node 22 y, en Windows, las [herramientas de compilación de C++](https://v2.tauri.app/start/prerequisites/).

```sh
cargo run -p publish -- keygen --out dev.key      # una sola vez; muestra la clave pública
cargo run -p publish -- add --key-file dev.key --meta ../mi-juego/launcher.json \
  --version 1.0.0 --build ../mi-juego/build/windows --executable juego.exe
npx serve -l 8800 dist                            # sirve el catálogo de prueba

cd app && npm install
CATALOG_PUBLIC_KEY=<clave pública> npm run tauri dev
```

En PowerShell, define la variable antes: `$env:CATALOG_PUBLIC_KEY = "<clave pública>"`.

Pruebas: `cargo test --workspace` y `npm run check` dentro de `app/`.

## Preparar un juego

1. Agrega `launcher.json` a la raíz del proyecto Godot:

   ```json
   { "id": "mi-juego", "name": "Mi juego", "description": "…", "cover": "cover.png" }
   ```

   El `id` no se cambia después de publicar.
2. En la exportación de Windows, desactiva **Embed PCK** y fija **File Version** y **Product Version** en `1.0.0.0`. Si se dejan vacíos, Godot escribe la versión del proyecto en el `.exe` y cada actualización vuelve a descargar unos 100 MB del motor. Con esto solo cambia el `.pck`.
3. Fija `application/config/custom_user_dir_name` antes de la primera versión, para que las partidas no cambien de carpeta.

Para volver a una versión anterior: `publish channel --game mi-juego --version 1.0.0`.

## Publicar el launcher

Al subir una etiqueta `v0.2.0`, el flujo **Publicar launcher** compila el instalador y lo publica. Configura antes, en *Settings → Secrets and variables → Actions*:

| Nombre | Tipo | Valor |
| --- | --- | --- |
| `CATALOG_URL` | variable | Dirección del catálogo |
| `CATALOG_PUBLIC_KEY` | variable | La que muestra `publish keygen` |
| `UPDATER_PUBLIC_KEY` | variable | Clave pública de `npm run tauri signer generate` |
| `TAURI_SIGNING_PRIVATE_KEY` | secreto | Clave privada de ese mismo comando |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | secreto | Su contraseña |

Guarda copia de las dos claves privadas fuera de GitHub. Si se pierden, los launchers ya instalados no podrán recibir actualizaciones.
