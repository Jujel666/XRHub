//! Ресурси Windows для hub.exe: піктограма (assets\hub.ico) і відомості про версію
//! (видно у «Властивості → Подробиці»). Версія береться з Cargo.toml — змінювати лише там.
fn main() {
    println!("cargo:rerun-if-changed=assets/hub.ico");
    println!("cargo:rerun-if-changed=Cargo.toml");
    let ver = std::env::var("CARGO_PKG_VERSION").unwrap();
    let mut nums: Vec<u32> = ver.split(|c: char| !c.is_ascii_digit()).filter_map(|s| s.parse().ok()).collect();
    nums.resize(4, 0);
    let comma = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let ico = std::path::Path::new(&dir).join("assets").join("hub.ico");
    let icon_line = if ico.exists() {
        format!("1 ICON \"{}\"\n", ico.display().to_string().replace('\\', "\\\\"))
    } else {
        String::new() // перша збірка: піктограму ще не згенеровано (installer\build.ps1 це зробить)
    };
    let rc = format!(
        r#"#pragma code_page(65001)
{icon_line}
1 VERSIONINFO
FILEVERSION {comma}
PRODUCTVERSION {comma}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "042204B0"
    BEGIN
      VALUE "CompanyName", "Jujel666"
      VALUE "FileDescription", "Хаб"
      VALUE "FileVersion", "{ver}"
      VALUE "InternalName", "hub"
      VALUE "LegalCopyright", "Copyright (c) 2026 Jujel666. MIT OR Apache-2.0"
      VALUE "OriginalFilename", "hub.exe"
      VALUE "ProductName", "Хаб"
      VALUE "ProductVersion", "{ver}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0422, 1200
  END
END
"#
    );
    let out = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("hub.rc");
    std::fs::write(&out, rc).unwrap();
    embed_resource::compile(&out, embed_resource::NONE).manifest_optional().unwrap();
}
