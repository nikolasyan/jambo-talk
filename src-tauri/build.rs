fn main() {
    // Recompila quando o código ou o nome do grupo mudam no build.
    println!("cargo:rerun-if-env-changed=JAMBO_GROUP_CODE");
    println!("cargo:rerun-if-env-changed=JAMBO_GROUP_NAME");
    tauri_build::build()
}
