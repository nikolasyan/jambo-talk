//! Põe o ícone, a versão e o manifesto dentro do `.exe`.

use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=icons");
    println!("cargo:rerun-if-changed=app.manifest");
    if env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    let var = |name: &str| env::var(name).unwrap_or_default();
    let part = |name: &str| var(name).parse::<u16>().unwrap_or(0);
    let version = var("CARGO_PKG_VERSION");
    let numbers = format!(
        "{},{},{},0",
        part("CARGO_PKG_VERSION_MAJOR"),
        part("CARGO_PKG_VERSION_MINOR"),
        part("CARGO_PKG_VERSION_PATCH")
    );
    let root = var("CARGO_MANIFEST_DIR").replace('\\', "/");
    // 1 é o ícone principal, 24 é o tipo "manifesto". 0416 é português do Brasil, em Unicode.
    let text = format!(
        r#"#pragma code_page(65001)
1 ICON "{root}/icons/icon.ico"
1 24 "{root}/app.manifest"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "041604B0"
    BEGIN
      VALUE "FileDescription", "Jambo Talk"
      VALUE "ProductName", "Jambo Talk"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0416, 1200
  END
END
"#
    );
    let file = PathBuf::from(var("OUT_DIR")).join("jambo.rc");
    fs::write(&file, text).expect("gravar o arquivo de recursos");
    // Sem o `rc.exe` do Windows SDK, para aqui: o app sairia sem ícone e borrado.
    embed_resource::compile_for(&file, [var("CARGO_PKG_NAME")], embed_resource::NONE)
        .manifest_required()
        .expect("pôr o ícone e o manifesto no executável (precisa do rc.exe do Windows SDK)");
}
