fn main() {
    // Sin comandos para la interfaz: solo los llama el núcleo en Rust.
    tauri_plugin::Builder::new(&[]).android_path("android").build();
}
