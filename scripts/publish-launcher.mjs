// Sube el instalador y, al final, el archivo que consulta el actualizador.
import { createHash } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const folder = process.argv[2];
const { SERVER_URL: server, UPLOAD_TOKEN: token, GITHUB_REF_NAME: tag } = process.env;
if (!token) throw new Error("Falta UPLOAD_TOKEN");

const installers = readdirSync(folder).filter((name) => name.endsWith("-setup.exe"));
if (installers.length !== 1) throw new Error(`Se esperaba un instalador, hay ${installers.length}`);

async function put(name, body, headers = {}) {
  const response = await fetch(`${server}/${name}`, {
    method: "PUT",
    headers: { Authorization: `Bearer ${token}`, ...headers },
    body,
  });
  if (!response.ok) throw new Error(`${name}: ${response.status} ${await response.text()}`);
}

const installer = readFileSync(join(folder, installers[0]));
const hash = createHash("sha256").update(installer).digest("hex");
await put(hash, installer, {
  "Content-Range": `bytes 0-${installer.length - 1}/${installer.length}`,
});
await put(
  "launcher.json",
  JSON.stringify({
    version: tag.replace(/^v/, ""),
    platforms: {
      "windows-x86_64": {
        url: `${server}/${hash}`,
        signature: readFileSync(join(folder, `${installers[0]}.sig`), "utf8"),
      },
    },
  }),
);
console.log(`Launcher ${tag} publicado en ${server}/download`);
