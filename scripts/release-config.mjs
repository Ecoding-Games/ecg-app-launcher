// Configuración que solo llevan los builds oficiales: versión y actualizador.
const need = (name) => {
  const value = process.env[name];
  if (!value) throw new Error(`Falta ${name}`);
  return value;
};

need("CATALOG_PUBLIC_KEY");

console.log(
  JSON.stringify({
    version: need("GITHUB_REF_NAME").replace(/^v/, ""),
    bundle: { createUpdaterArtifacts: true },
    plugins: {
      updater: {
        pubkey: need("UPDATER_PUBLIC_KEY"),
        endpoints: [`${need("CATALOG_URL")}/launcher.json`],
        windows: { installMode: "passive" },
      },
    },
  }),
);
