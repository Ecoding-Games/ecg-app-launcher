fn main() {
    println!("cargo:rerun-if-env-changed=CATALOG_URL");
    println!("cargo:rerun-if-env-changed=CATALOG_PUBLIC_KEY");
    println!("cargo:rerun-if-env-changed=DISCORD_APP_ID");
    println!("cargo:rerun-if-env-changed=ACCOUNTS_URL");
    tauri_build::build()
}
