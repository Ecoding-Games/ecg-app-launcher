#!/usr/bin/env bash
# Sube el instalador a R2 y, al final, el archivo que consulta el actualizador.
set -euo pipefail
version=${GITHUB_REF_NAME#v}
installers=("$1"/*-setup.exe)
[[ ${#installers[@]} == 1 && -f ${installers[0]} ]] || { echo "::error::Se esperaba un solo instalador en $1"; exit 1; }
installer=${installers[0]}
hash=$(sha256sum < "$installer" | cut -d ' ' -f 1)

put() { aws s3 cp --only-show-errors "${@:3}" "$1" "s3://$BUCKET/$2"; }

put "$installer" "$hash" --content-type application/octet-stream \
  --cache-control "public, max-age=31536000, immutable"
jq -n --arg version "$version" --arg url "$CATALOG_URL/$hash" --rawfile signature "$installer.sig" \
  '{$version, platforms: {"windows-x86_64": {$url, $signature}}}' > launcher.json
put launcher.json launcher.json --content-type application/json --cache-control no-cache
# La dirección fija que se comparte con los jugadores.
put "$installer" download --content-type application/octet-stream --cache-control no-cache \
  --content-disposition 'attachment; filename="eGames-setup.exe"'
echo "Launcher $version publicado en $CATALOG_URL/download"
