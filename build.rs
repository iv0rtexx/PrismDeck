use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/prismdeck.ico");
    println!("cargo:rerun-if-changed=build.rs");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let ico = manifest_dir.join("assets").join("prismdeck.ico");
    if !ico.exists() {
        return;
    }

    let ico_escaped = ico.to_string_lossy().replace('\\', "\\\\");
    let rc_content = format!(
        r#"1 ICON "{ico_escaped}"
1 VERSIONINFO
FILEVERSION 1,3,0,1
PRODUCTVERSION 1,3,0,1
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "iv0rtexx / PrismDeck (MIT Open Source)"
      VALUE "FileDescription", "PrismDeck - Native Windows 10/11 Liquid-Glass Game Dock Launcher"
      VALUE "FileVersion", "1.3.0-beta.1"
      VALUE "InternalName", "PrismDeck"
      VALUE "LegalCopyright", "Copyright (c) 2026 iv0rtexx - MIT License"
      VALUE "OriginalFilename", "PrismDeck.exe"
      VALUE "ProductName", "PrismDeck"
      VALUE "ProductVersion", "1.3.0-beta.1"
      VALUE "Comments", "https://github.com/iv0rtexx/PrismDeck"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"#
    );

    let rc_path = out_dir.join("prismdeck.rc");
    if fs::write(&rc_path, rc_content).is_err() {
        return;
    }

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env == "msvc" {
        let res_path = out_dir.join("prismdeck.res");
        if Command::new("rc.exe")
            .args(["/nologo", "/fo"])
            .arg(&res_path)
            .arg(&rc_path)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            println!("cargo:rustc-link-arg-bins={}", res_path.display());
        }
    } else if target_env == "gnu" {
        let obj_path = out_dir.join("prismdeck_res.o");
        for tool in ["windres.exe", "x86_64-w64-mingw32-windres.exe"] {
            let ok = Command::new(tool)
                .arg(&rc_path)
                .arg("-O")
                .arg("coff")
                .arg("-o")
                .arg(&obj_path)
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if ok {
                println!("cargo:rustc-link-arg-bins={}", obj_path.display());
                break;
            }
        }
    }
}
