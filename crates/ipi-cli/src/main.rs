use ipi_core::{EmbeddingModel, Index};
use std::path::Path;
use walkdir::WalkDir;

fn build_index(dir: &Path, model: &mut EmbeddingModel) -> anyhow::Result<Index> {
    let mut index = Index::new();

    let mut paths: Vec<_> = WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .map(|e| e.path().to_path_buf())
        .filter(|p| {
            !p.components()
                .any(|c| c.as_os_str().to_str().is_some_and(|s| s.starts_with('.')))
                && matches!(p.extension().and_then(|e| e.to_str()), Some("md" | "txt"))
        })
        .collect();
    paths.sort();

    for path in &paths {
        let bytes = std::fs::read(path)?;
        let text = String::from_utf8_lossy(&bytes);
        let vector = model.embed("doc", &text)?;
        let title = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        index.add(title, &bytes, vector);
    }

    Ok(index)
}

fn main() -> anyhow::Result<()> {
    println!("IPI CLI — {}", ipi_core::version_note());

    let mut model = EmbeddingModel::load_default()?;
    let index = build_index(Path::new("docs/"), &mut model)?;
    println!("indexed {} documents", index.len());

    if let Some(query) = std::env::args().nth(1) {
        let vector = model.embed("query", &query)?;
        for (entry, score) in index.search(&vector, 5) {
            println!("{score:>12}  {}", entry.title);
        }
    }

    Ok(())
}
