use ipi_core::{EmbeddingModel, Index};
use std::path::{Path, PathBuf};

const DEFAULT_INDEX: &str = "index.ipi";
const DEFAULT_DOCS: &str = "docs";
const DEFAULT_SAMPLE: &str = "data/sample";
const DEFAULT_K: usize = 5;
const DEFAULT_CLUSTERS: usize = 1;

// `k` requests up to k cells; if they can't hold the data under the cap, the
// builder uses the minimum number of shards needed instead.
fn build_index(dir: &Path, model: &mut EmbeddingModel, k: usize) -> anyhow::Result<Index> {
    let index = if k <= 1 {
        ipi_core::build_index(dir, model)
    } else {
        ipi_core::build_index_clustered(
            dir,
            model,
            k,
            &ipi_core::clustering::FixedPointKMeans::default(),
        )
    };
    index.map_err(|e| anyhow::anyhow!("{e}"))
}

fn save_index(index: &Index, path: &Path) -> anyhow::Result<()> {
    std::fs::write(path, index.to_bytes()?)?;
    Ok(())
}

fn load_index(path: &Path) -> anyhow::Result<Index> {
    Ok(Index::from_bytes(&std::fs::read(path)?)?)
}

/// Print the shard/cell layout of an index (what k-means produced).
fn print_structure(index: &Index) {
    let mut sizes: Vec<usize> = Vec::new();
    for shard in &index.shards {
        sizes.push(shard.entries.len());
    }

    println!("  entries: {}", index.len());
    println!("  shards:  {}", index.shards.len());
    if !sizes.is_empty() {
        let shown = sizes
            .iter()
            .take(12)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let suffix = if sizes.len() > 12 { ", …" } else { "" };
        println!("  cell sizes: [{shown}{suffix}]");
    }
}

fn load_or_build(path: &Path, dir: &Path, model: &mut EmbeddingModel) -> anyhow::Result<Index> {
    if path.exists() {
        return load_index(path);
    }
    let index = build_index(dir, model, DEFAULT_CLUSTERS)?;
    save_index(&index, path)?;
    println!("indexed {} entries into {}", index.len(), path.display());
    Ok(index)
}

fn run_search(
    index: &Index,
    model: &mut EmbeddingModel,
    query: &str,
    k: usize,
    probes: usize,
    explain: bool,
) -> anyhow::Result<()> {
    let vector = model.embed("query", query)?;
    let (hits, stats) = index.search_documents_with_stats(&vector, k, probes);
    for (entry, score) in hits {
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

    let probes_label = if probes == 0 {
        format!("all {}", stats.shards_probed())
    } else {
        format!("{} of {}", stats.shards_probed(), stats.shards_total)
    };
    println!();
    println!(
        "probes {probes_label}  |  shards scanned {}/{}  |  pruned by radius {}  |  vectors {}/{}",
        stats.shards_scanned,
        stats.shards_total,
        stats.shards_pruned,
        stats.entries_scanned,
        stats.entries_total
    );
    if explain {
        println!("  shard  centroid-score       radius        upper  action  entries");
        for probe in &stats.probes {
            println!(
                "  {:<5}  {:>14}  {:>11}  {:>11}  {:<5}  {}",
                probe.shard,
                probe.centroid_score,
                probe.radius,
                probe.upper,
                if probe.scanned { "scan" } else { "prune" },
                probe.entries
            );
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
            let mut clusters = DEFAULT_CLUSTERS;
            let mut iter = args[1..].iter();
            while let Some(arg) = iter.next() {
                match arg.as_str() {
                    "--out" | "-o" => {
                        let value = iter
                            .next()
                            .ok_or_else(|| anyhow::anyhow!("--out needs a path"))?;
                        out = PathBuf::from(value);
                    }
                    "--dir" | "--docs" | "-d" => {
                        let value = iter
                            .next()
                            .ok_or_else(|| anyhow::anyhow!("--dir needs a path"))?;
                        dir = PathBuf::from(value);
                    }
                    "--k" | "-k" => {
                        let value = iter
                            .next()
                            .ok_or_else(|| anyhow::anyhow!("--k needs a number"))?;
                        clusters = value.parse()?;
                    }
                    other => dir = PathBuf::from(other),
                }
            }
            let index = build_index(&dir, &mut model, clusters)?;
            save_index(&index, &out)?;
            println!("indexed {} entries into {}", index.len(), out.display());
            print_structure(&index);
        }
        Some("search") => {
            let mut index_path = PathBuf::from(DEFAULT_INDEX);
            let mut k = DEFAULT_K;
            let mut probes = 0usize;
            let mut explain = false;
            let mut docs_dir = PathBuf::from(DEFAULT_DOCS);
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
                    "--dir" | "--docs" | "-d" => {
                        let value = iter
                            .next()
                            .ok_or_else(|| anyhow::anyhow!("--dir needs a path"))?;
                        docs_dir = PathBuf::from(value);
                    }
                    "--k" | "-k" => {
                        let value = iter
                            .next()
                            .ok_or_else(|| anyhow::anyhow!("--k needs a number"))?;
                        k = value.parse()?;
                    }
                    "--probes" | "-p" => {
                        let value = iter
                            .next()
                            .ok_or_else(|| anyhow::anyhow!("--probes needs a number"))?;
                        probes = value.parse()?;
                    }
                    "--explain" | "-x" => explain = true,
                    other => query.push(other.to_string()),
                }
            }
            if query.is_empty() {
                anyhow::bail!(
                    "usage: ipi-cli search <query> [--index PATH] [--dir PATH] [--k N] [--probes N] [--explain]"
                );
            }
            let index = load_or_build(&index_path, &docs_dir, &mut model)?;
            run_search(&index, &mut model, &query.join(" "), k, probes, explain)?;
        }
        Some("eval") => {
            let mut k = 5usize;
            let mut dir = PathBuf::from(DEFAULT_SAMPLE);
            let mut limit = ipi_core::eval::DEFAULT_QUERIES;
            let mut iter = args[1..].iter();
            while let Some(arg) = iter.next() {
                match arg.as_str() {
                    "--k" | "-k" => {
                        let value = iter
                            .next()
                            .ok_or_else(|| anyhow::anyhow!("--k needs a number"))?;
                        k = value.parse()?;
                    }
                    "--dir" | "--docs" | "-d" => {
                        let value = iter
                            .next()
                            .ok_or_else(|| anyhow::anyhow!("--dir needs a path"))?;
                        dir = PathBuf::from(value);
                    }
                    "--limit" | "-n" => {
                        let value = iter
                            .next()
                            .ok_or_else(|| anyhow::anyhow!("--limit needs a number"))?;
                        limit = value.parse()?;
                    }
                    other => anyhow::bail!("unknown eval option: {other}"),
                }
            }
            let report = ipi_core::eval::evaluate_sample(&mut model, &dir, limit)
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            println!(
                "sample corpus: {} documents, {} chunks, {} queries",
                report.doc_count,
                report.chunk_count,
                report.rows.len()
            );
            for n in 1..=k.min(report.rows.len()) {
                println!("recall@{n}: {:.3}", report.recall_at(n));
            }
            for row in &report.rows {
                if !matches!(row.rank, Some(r) if r < k) {
                    println!(
                        "  miss: {:?} -> {:?}, ranked {:?}",
                        row.query, row.expected, row.rank
                    );
                }
            }
        }
        Some("inspect") => {
            let mut index_path = PathBuf::from(DEFAULT_INDEX);
            let mut iter = args[1..].iter();
            while let Some(arg) = iter.next() {
                match arg.as_str() {
                    "--index" | "-i" => {
                        let value = iter
                            .next()
                            .ok_or_else(|| anyhow::anyhow!("--index needs a path"))?;
                        index_path = PathBuf::from(value);
                    }
                    other => anyhow::bail!("unknown inspect option: {other}"),
                }
            }
            let index = load_index(&index_path)?;
            println!("index: {}", index_path.display());
            print_structure(&index);
        }
        Some(_) => {
            // Backwards compatible: bare arguments are the query.
            let index = load_or_build(
                Path::new(DEFAULT_INDEX),
                Path::new(DEFAULT_DOCS),
                &mut model,
            )?;
            run_search(&index, &mut model, &args.join(" "), DEFAULT_K, 0, false)?;
        }
        None => {
            let index = build_index(Path::new(DEFAULT_DOCS), &mut model, DEFAULT_CLUSTERS)?;
            save_index(&index, Path::new(DEFAULT_INDEX))?;
            println!("indexed {} entries into {DEFAULT_INDEX}", index.len());
        }
    }

    Ok(())
}
