fn main() {
    println!("cargo:rerun-if-env-changed=CATALOG_URL");
    println!("cargo:rerun-if-env-changed=CATALOG_PUBLIC_KEY");
    println!("cargo:rerun-if-env-changed=DISCORD_APP_ID");
    tauri_build::build()
}
