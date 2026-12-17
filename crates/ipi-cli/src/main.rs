use ipi_core::{CHUNK_CHARS, CHUNK_OVERLAP, EmbeddingModel, Index};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

const DEFAULT_INDEX: &str = "index.ipi";
const DEFAULT_DOCS: &str = "docs";
const DEFAULT_K: usize = 5;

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
        let title = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();

        let spans = ipi_core::chunk_spans(&text, CHUNK_CHARS, CHUNK_OVERLAP);
        let total = spans.len() as u32;
        let path_label = path.to_string_lossy();
        for (i, (start, end)) in spans.iter().enumerate() {
            let chunk = &text[*start..*end];
            let vector = model.embed("doc", chunk)?;
            index.add_chunk(
                &title,
                &path_label,
                &bytes,
                i as u32,
                total,
                *start,
                *end,
                chunk,
                vector,
            );
        }
    }

    Ok(index)
}

fn save_index(index: &Index, path: &Path) -> anyhow::Result<()> {
    std::fs::write(path, index.to_bytes()?)?;
    Ok(())
}

fn load_index(path: &Path) -> anyhow::Result<Index> {
    Ok(Index::from_bytes(&std::fs::read(path)?)?)
}

fn load_or_build(path: &Path, dir: &Path, model: &mut EmbeddingModel) -> anyhow::Result<Index> {
    if path.exists() {
        return load_index(path);
    }
    let index = build_index(dir, model)?;
    save_index(&index, path)?;
    println!("indexed {} entries into {}", index.len(), path.display());
    Ok(index)
}

fn run_search(
    index: &Index,
    model: &mut EmbeddingModel,
    query: &str,
    k: usize,
) -> anyhow::Result<()> {
    let vector = model.embed("query", query)?;
    for (entry, score) in index.search_documents(&vector, k) {
        println!(
            "{score:>12}  {} [{}/{}]",
            entry.title,
            entry.chunk_index + 1,
            entry.chunk_total
        );
        if !entry.snippet.is_empty() {
            println!("              {}", entry.snippet.replace('\n', " "));
        }
    }
    Ok(())
}

fn main() -> anyhow::Result<()> {
    println!("IPI CLI — {}", ipi_core::version_note());

    let mut model = EmbeddingModel::load_default()?;
    let args: Vec<String> = std::env::args().skip(1).collect();

    match args.first().map(String::as_str) {
        Some("build") => {
            let mut out = PathBuf::from(DEFAULT_INDEX);
            let mut dir = PathBuf::from(DEFAULT_DOCS);
            let mut iter = args[1..].iter();
            while let Some(arg) = iter.next() {
                match arg.as_str() {
                    "--out" | "-o" => {
                        let value = iter
                            .next()
                            .ok_or_else(|| anyhow::anyhow!("--out needs a path"))?;
                        out = PathBuf::from(value);
                    }
                    other => dir = PathBuf::from(other),
                }
            }
            let index = build_index(&dir, &mut model)?;
            save_index(&index, &out)?;
            println!("indexed {} entries into {}", index.len(), out.display());
        }
        Some("search") => {
            let mut index_path = PathBuf::from(DEFAULT_INDEX);
            let mut k = DEFAULT_K;
            let mut query = Vec::new();
            let mut iter = args[1..].iter();
            while let Some(arg) = iter.next() {
                match arg.as_str() {
                    "--index" | "-i" => {
                        let value = iter
                            .next()
                            .ok_or_else(|| anyhow::anyhow!("--index needs a path"))?;
                        index_path = PathBuf::from(value);
                    }
                    "--k" | "-k" => {
                        let value = iter
                            .next()
                            .ok_or_else(|| anyhow::anyhow!("--k needs a number"))?;
                        k = value.parse()?;
                    }
                    other => query.push(other.to_string()),
                }
            }
            if query.is_empty() {
                anyhow::bail!("usage: ipi-cli search <query> [--index PATH] [--k N]");
            }
            let index = load_or_build(&index_path, Path::new(DEFAULT_DOCS), &mut model)?;
            run_search(&index, &mut model, &query.join(" "), k)?;
        }
        Some(_) => {
            // Backwards compatible: bare arguments are the query.
            let index = load_or_build(
                Path::new(DEFAULT_INDEX),
                Path::new(DEFAULT_DOCS),
                &mut model,
            )?;
            run_search(&index, &mut model, &args.join(" "), DEFAULT_K)?;
        }
        None => {
            let index = build_index(Path::new(DEFAULT_DOCS), &mut model)?;
            save_index(&index, Path::new(DEFAULT_INDEX))?;
            println!("indexed {} entries into {DEFAULT_INDEX}", index.len());
        }
    }

    Ok(())
}
