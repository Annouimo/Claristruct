use std::{env, fs, io::Write, path::PathBuf};

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=frontend/dist");
    println!(
        "cargo:rustc-env=CLARISTRUCT_TARGET={}",
        env::var("TARGET").unwrap()
    );
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("frontend_assets.rs");
    let mut generated = fs::File::create(out)?;
    writeln!(generated, "&[")?;
    if env::var_os("CARGO_FEATURE_EMBEDDED_UI").is_some() {
        let dist = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("frontend/dist");
        if !dist.join("index.html").is_file() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "Run npm --prefix frontend ci and npm --prefix frontend run build before enabling embedded-ui",
            ));
        }
        let mut paths = fs::read_dir(dist.join("assets"))?
            .map(|entry| entry.map(|asset| asset.path()))
            .collect::<Result<Vec<_>, _>>()?;
        paths.sort();
        for path in std::iter::once(dist.join("index.html")).chain(paths) {
            let name = path
                .strip_prefix(&dist)
                .unwrap()
                .to_str()
                .unwrap()
                .replace('\\', "/");
            writeln!(generated, "({name:?}, include_bytes!({path:?})),")?;
        }
    }
    writeln!(generated, "]")
}
