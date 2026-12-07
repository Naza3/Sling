use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=sling.rc");
    println!("cargo:rerun-if-changed=sling.manifest.xml");
    println!("cargo:rerun-if-changed=../../assets/icons/sling.ico");
    println!("cargo:rerun-if-env-changed=CARGO_PKG_VERSION");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let rc_file = manifest_dir.join("sling.rc");
    let res_file = out_dir.join("sling.res");

    let Some(rc_exe) = find_rc_exe() else {
        println!(
            "cargo:warning=Windows SDK rc.exe not found; sling.exe will build without embedded icon resource"
        );
        return;
    };

    let major = env::var("CARGO_PKG_VERSION_MAJOR").unwrap_or_else(|_| "0".into());
    let minor = env::var("CARGO_PKG_VERSION_MINOR").unwrap_or_else(|_| "1".into());
    let patch = env::var("CARGO_PKG_VERSION_PATCH").unwrap_or_else(|_| "0".into());
    let version_header = out_dir.join("sling_version.h");
    let header_body = format!(
        "#define SLING_VER_MAJOR {major}\n\
         #define SLING_VER_MINOR {minor}\n\
         #define SLING_VER_PATCH {patch}\n\
         #define SLING_VER_STR \"{major}.{minor}.{patch}.0\"\n"
    );
    fs::write(&version_header, header_body).expect("failed to write sling_version.h");

    let mut cmd = Command::new(&rc_exe);
    cmd.current_dir(&manifest_dir)
        .arg("/nologo")
        .arg("/DSLING_HAS_VERSION_HEADER")
        .arg("/I")
        .arg(&out_dir)
        .arg("/fo")
        .arg(&res_file);

    // Ensure `<winver.h>` resolves even when cargo runs outside a VS Developer Prompt.
    if let Some(include_dirs) = find_sdk_include_dirs(&rc_exe) {
        for dir in include_dirs {
            cmd.arg("/I").arg(dir);
        }
    }
    cmd.arg(&rc_file);

    let output = match cmd.output() {
        Ok(out) => out,
        Err(err) => {
            println!(
                "cargo:warning=Failed to invoke rc.exe ({}): {err}",
                rc_exe.display()
            );
            return;
        }
    };

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        panic!("rc.exe failed while compiling sling.rc:\nstdout: {stdout}\nstderr: {stderr}");
    }

    println!("cargo:rustc-link-arg-bin=sling={}", res_file.display());
}

fn find_rc_exe() -> Option<PathBuf> {
    if Command::new("rc.exe")
        .arg("/?")
        .output()
        .is_ok_and(|o| o.status.success() || !o.stdout.is_empty() || !o.stderr.is_empty())
    {
        return Some(PathBuf::from("rc.exe"));
    }

    let arch_dir = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86") => "x86",
        _ => "x64",
    };

    let mut candidates: Vec<PathBuf> = Vec::new();
    for base in [
        r"C:\Program Files (x86)\Windows Kits\10\bin",
        r"C:\Program Files\Windows Kits\10\bin",
    ] {
        let Ok(entries) = fs::read_dir(base) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path().join(arch_dir).join("rc.exe");
            if p.is_file() {
                candidates.push(p);
            }
        }
    }
    candidates.sort();
    candidates.pop()
}

fn find_sdk_include_dirs(rc_exe: &Path) -> Option<Vec<PathBuf>> {
    // Expected layout: ...\Windows Kits\10\bin\<version>\<arch>\rc.exe
    let arch_dir = rc_exe.parent()?;
    let ver_dir = arch_dir.parent()?;
    let ver_name = ver_dir.file_name()?;
    let kits_root = ver_dir.parent()?.parent()?;
    let inc_root = kits_root.join("Include").join(ver_name);
    let dirs: Vec<PathBuf> = ["um", "shared"]
        .into_iter()
        .map(|sub| inc_root.join(sub))
        .filter(|p| p.is_dir())
        .collect();
    (!dirs.is_empty()).then_some(dirs)
}
