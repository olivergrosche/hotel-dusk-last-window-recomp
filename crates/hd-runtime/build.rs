//! Compiles the generated C code of each game if it exists. It is derived from the
//! ROM, so it is never in the repository; without it `has_generated` stays unset,
//! or `has_generated_lw` for Last Window. The same with the feature `package`: that
//! program is given to others.

use std::path::Path;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(has_generated, has_generated_lw)");
    println!("cargo::rerun-if-changed=include/hd_runtime.h");
    // The folders are those of hd-recomp
    compile("../../generated", "hd", "has_generated");
    compile("../../generated-lw", "lw", "has_generated_lw");
}

/// The tables have the name of the game in front.
fn compile(folder: &str, name: &str, cfg: &str) {
    let dir = Path::new(folder);
    let list = dir.join("files.txt");
    println!("cargo::rerun-if-changed={}", list.display());
    if std::env::var_os("CARGO_FEATURE_PACKAGE").is_some() {
        return;
    }
    let Ok(names) = std::fs::read_to_string(&list) else {
        return;
    };
    let files: Vec<_> = names.lines().map(|name| dir.join(name)).collect();
    println!("cargo::rerun-if-changed={}", dir.join("functions.h").display());
    for file in &files {
        println!("cargo::rerun-if-changed={}", file.display());
    }
    let mut build = cc::Build::new();
    for table in ["functions", "function_count"] {
        build.define(&format!("hd_{table}"), Some(format!("{name}_{table}").as_str()));
    }
    build.files(&files).include("include").include(dir).opt_level(2).compile(&format!("{name}_generated"));
    println!("cargo::rustc-cfg={cfg}");
}
