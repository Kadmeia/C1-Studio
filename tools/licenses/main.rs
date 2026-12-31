use std::{fmt::Write, fs, path::Path, process::Command};
fn main() {
    let mut text = String::from(include_str!("../../models/NOTICE.txt"));
    text.push('\n');
    text.push_str(include_str!("../../models/LICENSE-DPDFNet"));
    let mut seen = std::collections::BTreeSet::new();
    for manifest in [
        "mac/Cargo.toml",
        "windows/app/Cargo.toml",
        "windows/obs/Cargo.toml",
    ] {
        let out = Command::new("cargo")
            .args([
                "metadata",
                "--manifest-path",
                manifest,
                "--locked",
                "--offline",
                "--format-version",
                "1",
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let meta: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        for p in meta["packages"].as_array().unwrap() {
            let name = p["name"].as_str().unwrap();
            if matches!(name, "voice" | "c1-mac" | "c1-studio" | "c1-obs")
                || !seen.insert(p["id"].as_str().unwrap().to_owned())
            {
                continue;
            }
            writeln!(
                text,
                "\n{} {} {} {}",
                name,
                p["version"].as_str().unwrap(),
                p["license"].as_str().unwrap_or(""),
                p["repository"].as_str().unwrap_or("")
            )
            .unwrap();
            let dir = Path::new(p["manifest_path"].as_str().unwrap())
                .parent()
                .unwrap();
            let mut files = fs::read_dir(dir)
                .unwrap()
                .map(|f| f.unwrap().path())
                .collect::<Vec<_>>();
            files.sort();
            for path in files {
                if path.is_file()
                    && ["LICENSE", "COPYING", "NOTICE"].iter().any(|prefix| {
                        path.file_name()
                            .unwrap()
                            .to_string_lossy()
                            .starts_with(prefix)
                    })
                {
                    writeln!(
                        text,
                        "{}",
                        String::from_utf8_lossy(&fs::read(path).unwrap())
                    )
                    .unwrap();
                }
            }
        }
    }
    fs::write(
        "stage/Applications/C1 Studio.app/Contents/Resources/ThirdParty.txt",
        text.lines()
            .map(str::trim_end)
            .collect::<Vec<_>>()
            .join("\n")
            + "\n",
    )
    .unwrap();
}
