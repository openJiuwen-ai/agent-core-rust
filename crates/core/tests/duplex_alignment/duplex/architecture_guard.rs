use std::path::Path;
pub(super) fn production_sources(folder: &str) -> Vec<(String, String)> {
    fn visit(root: &Path, files: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(root).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                visit(&path, files);
            } else if path.extension().is_some_and(|x| x == "rs") {
                let code = std::fs::read_to_string(&path).unwrap();
                let body = code
                    .split("#[cfg(test)]")
                    .next()
                    .unwrap()
                    .lines()
                    .filter(|l| !l.trim_start().starts_with("//"))
                    .collect::<Vec<_>>()
                    .join("\n");
                files.push((
                    path.file_name().unwrap().to_string_lossy().into_owned(),
                    body,
                ));
            }
        }
    }
    let mut files = vec![];
    visit(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/duplex_agent")
            .join(folder),
        &mut files,
    );
    files
}
