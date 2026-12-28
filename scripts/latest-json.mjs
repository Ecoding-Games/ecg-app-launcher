// Genera el archivo que consulta el actualizador del launcher.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const folder = process.argv[2];
const installers = readdirSync(folder).filter((name) => name.endsWith("-setup.exe"));
if (installers.length !== 1) throw new Error(`Se esperaba un instalador, hay ${installers.length}`);

const { GITHUB_REPOSITORY: repo, GITHUB_REF_NAME: tag } = process.env;
console.log(
  JSON.stringify({
    version: tag.replace(/^v/, ""),
    platforms: {
      "windows-x86_64": {
        url: `https://github.com/${repo}/releases/download/${tag}/${installers[0]}`,
        signature: readFileSync(join(folder, `${installers[0]}.sig`), "utf8"),
      },
    },
  }),
);
