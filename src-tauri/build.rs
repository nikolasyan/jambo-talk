fn main() {
    // O Tauri não avisa o Cargo quando só os ícones mudam: sem isto o .exe sai
    // com o ícone antigo (barra de tarefas e mixer do Windows).
    println!("cargo:rerun-if-changed=icons");
    // Recompila quando o nome inicial do grupo muda no build.
    println!("cargo:rerun-if-env-changed=JAMBO_GROUP_NAME");
    tauri_build::build()
}
