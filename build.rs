use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn find_rc_exe() -> Option<PathBuf> {
    // 1. Check PATH first
    if Command::new("rc.exe")
        .arg("/?")
        .output()
        .map(|o| !o.stdout.is_empty() || !o.stderr.is_empty())
        .unwrap_or(false)
    {
        return Some(PathBuf::from("rc.exe"));
    }

    // 2. Scan standard Windows 10/11 SDK locations (newest version first!)
    //    (GitHub Actions `windows-latest` runners do NOT put rc.exe on PATH by default.)
    let mut candidates: Vec<PathBuf> = Vec::new();
    for base in [
        r"C:\Program Files (x86)\Windows Kits\10\bin",
        r"C:\Program Files\Windows Kits\10\bin",
    ] {
        let dir = PathBuf::from(base);
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for ent in entries.flatten() {
            let ver_dir = ent.path();
            if !ver_dir.is_dir() {
                continue;
            }
            for arch in ["x64", "x86"] {
                let rc = ver_dir.join(arch).join("rc.exe");
                if rc.is_file() {
                    candidates.push(rc);
                }
            }
        }
    }
    candidates.sort();
    candidates.pop()
}

fn parse_win_version(ver: &str) -> (u16, u16, u16, u16) {
    let (core, pre) = match ver.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (ver, None),
    };
    let mut nums = core.split('.').map(|s| s.parse::<u16>().unwrap_or(0));
    let major = nums.next().unwrap_or(0);
    let minor = nums.next().unwrap_or(0);
    let patch = nums.next().unwrap_or(0);
    let build = pre
        .and_then(|p| p.rsplit('.').next())
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    (major, minor, patch, build)
}

fn main() {
    println!("cargo:rerun-if-changed=assets/prismdeck.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let ico = manifest_dir.join("assets").join("prismdeck.ico");
    if !ico.exists() {
        println!("cargo:warning=assets/prismdeck.ico missing; skipping icon embedding");
        return;
    }

    let pkg_ver = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".to_string());
    let (v_maj, v_min, v_pat, v_bld) = parse_win_version(&pkg_ver);
    let ico_escaped = ico.to_string_lossy().replace('\\', "\\\\");
    let rc_content = format!(
        r#"1 ICON "{ico_escaped}"
1 VERSIONINFO
FILEVERSION {v_maj},{v_min},{v_pat},{v_bld}
PRODUCTVERSION {v_maj},{v_min},{v_pat},{v_bld}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "iv0rtexx / PrismDeck (MIT Open Source)"
      VALUE "FileDescription", "PrismDeck - Native Windows 10/11 Liquid-Glass Game Dock Launcher"
      VALUE "FileVersion", "{pkg_ver}"
      VALUE "InternalName", "PrismDeck"
      VALUE "LegalCopyright", "Copyright (c) 2026 iv0rtexx - MIT License"
      VALUE "OriginalFilename", "PrismDeck.exe"
      VALUE "ProductName", "PrismDeck"
      VALUE "ProductVersion", "{pkg_ver}"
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
    if let Err(e) = fs::write(&rc_path, rc_content) {
        println!("cargo:warning=Failed to write prismdeck.rc: {e}");
        return;
    }

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env == "msvc" {
        let manifest_content = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="{v_maj}.{v_min}.{v_pat}.{v_bld}" processorArchitecture="amd64" name="iv0rtexx.PrismDeck" type="win32"/>
  <description>PrismDeck - Native Windows 10/11 Liquid-Glass Game Dock Launcher</description>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>
"#
        );
        let manifest_path = out_dir.join("prismdeck.manifest");
        if fs::write(&manifest_path, manifest_content).is_ok() {
            println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
            println!(
                "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
                manifest_path.display()
            );
        }

        let Some(rc_exe) = find_rc_exe() else {
            println!("cargo:warning=rc.exe not found in PATH or Windows Kits SDK; icon not embedded!");
            return;
        };
        let res_path = out_dir.join("prismdeck.res");
        let status = Command::new(&rc_exe)
            .args(["/nologo", "/fo"])
            .arg(&res_path)
            .arg(&rc_path)
            .status();
        match status {
            Ok(s) if s.success() => {
                println!("cargo:rustc-link-arg-bins={}", res_path.display());
            }
            Ok(s) => {
                println!("cargo:warning=rc.exe ({}) exited with {s}", rc_exe.display());
            }
            Err(e) => {
                println!("cargo:warning=Failed to run rc.exe ({}): {e}", rc_exe.display());
            }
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
