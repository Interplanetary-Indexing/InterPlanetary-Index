#![cfg(target_arch = "wasm32")]

use wasm_bindgen::prelude::*;

#[wasm_bindgen(js_name = chunkText)]
pub fn chunk_text(text: &str) -> Result<String, JsValue> {
    let chunks: Vec<_> = ipi_core::chunk_spans(
        text,
        ipi_core::CHUNK_CHARS,
        ipi_core::CHUNK_OVERLAP,
    )
    .into_iter()
    .map(
        |(start, end)| serde_json::json!({ "start": start, "end": end, "text": &text[start..end] }),
    )
    .collect();
    serde_json::to_string(&chunks).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[wasm_bindgen]
pub struct EmbeddingModel {
    inner: ipi_core::EmbeddingModel,
}

#[wasm_bindgen]
impl EmbeddingModel {
    #[wasm_bindgen(js_name = load)]
    pub async fn load(
        model_bytes: Vec<u8>,
        tokenizer_bytes: Vec<u8>,
    ) -> Result<EmbeddingModel, JsValue> {
        let inner = ipi_core::EmbeddingModel::load(&model_bytes, &tokenizer_bytes)
            .await
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        Ok(Self { inner })
    }

    pub async fn embed(&mut self, data_type: &str, text: &str) -> Result<Vec<i32>, JsValue> {
        self.inner
            .embed(data_type, text)
            .await
            .map_err(|e| JsValue::from_str(&e.to_string()))
    }
}

#[wasm_bindgen]
pub struct Index {
    inner: ipi_core::Index,
}

#[wasm_bindgen]
impl Index {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self {
            inner: ipi_core::Index::new(),
        }
    }

    pub fn add(&mut self, title: &str, bytes: &[u8], vector: Vec<i32>) {
        self.inner.add(title, bytes, vector);
    }

    #[wasm_bindgen(js_name = addChunk)]
    #[allow(clippy::too_many_arguments)]
    pub fn add_chunk(
        &mut self,
        title: &str,
        path: &str,
        bytes: &[u8],
        chunk_index: u32,
        chunk_total: u32,
        start: usize,
        end: usize,
        snippet: &str,
        vector: Vec<i32>,
    ) {
        self.inner.add_chunk(
            title,
            path,
            bytes,
            chunk_index,
            chunk_total,
            start,
            end,
            snippet,
            vector,
        );
    }

    #[wasm_bindgen(js_name = searchDocuments)]
    pub fn search_documents(&self, query: Vec<i32>, k: usize) -> Result<String, JsValue> {
        let hits: Vec<_> = self
            .inner
            .search_documents(&query, k)
            .into_iter()
            .map(|(entry, score)| {
                serde_json::json!({
                    "doc_id": entry.doc_id,
                    "title": entry.title,
                    "path": entry.path,
                    "chunk_index": entry.chunk_index,
                    "chunk_total": entry.chunk_total,
                    "start": entry.start,
                    "end": entry.end,
                    "snippet": entry.snippet,
                    "score": score,
                })
            })
            .collect();
        serde_json::to_string(&hits).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    /// Document search over the top-`probes` shards (`0` = exact).
    #[wasm_bindgen(js_name = searchDocumentsProbed)]
    pub fn search_documents_probed(
        &self,
        query: Vec<i32>,
        k: usize,
        probes: usize,
    ) -> Result<String, JsValue> {
        let hits: Vec<_> = self
            .inner
            .search_documents_probed(&query, k, probes)
            .into_iter()
            .map(|(entry, score)| {
                serde_json::json!({
                    "doc_id": entry.doc_id,
                    "title": entry.title,
                    "path": entry.path,
                    "chunk_index": entry.chunk_index,
                    "chunk_total": entry.chunk_total,
                    "start": entry.start,
                    "end": entry.end,
                    "snippet": entry.snippet,
                    "score": score,
                })
            })
            .collect();
        serde_json::to_string(&hits).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    /// Document search plus per-shard probe/prune stats.
    #[wasm_bindgen(js_name = searchDocumentsWithStats)]
    pub fn search_documents_with_stats(
        &self,
        query: Vec<i32>,
        k: usize,
        probes: usize,
    ) -> Result<String, JsValue> {
        let (hits, stats) = self.inner.search_documents_with_stats(&query, k, probes);
        let hits: Vec<_> = hits
            .into_iter()
            .map(|(entry, score)| {
                serde_json::json!({
                    "doc_id": entry.doc_id,
                    "title": entry.title,
                    "path": entry.path,
                    "chunk_index": entry.chunk_index,
                    "chunk_total": entry.chunk_total,
                    "start": entry.start,
                    "end": entry.end,
                    "snippet": entry.snippet,
                    "score": score,
                })
            })
            .collect();
        serde_json::to_string(&serde_json::json!({ "hits": hits, "stats": stats }))
            .map_err(|e| JsValue::from_str(&e.to_string()))
    }

    pub fn len(&self) -> usize {
        self.inner.len()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    /// Rebuild the index as `k` deterministic k-means cells. Returns the number
    /// of cells. Query-time probing is left to the caller.
    #[wasm_bindgen(js_name = cluster)]
    pub fn cluster(&mut self, k: usize) -> usize {
        self.inner.cluster(k)
    }

    /// Number of cells across all shards.
    #[wasm_bindgen(js_name = cellCount)]
    pub fn cell_count(&self) -> usize {
        self.inner.cell_count()
    }

    pub fn search(&self, query: Vec<i32>, k: usize) -> Result<String, JsValue> {
        let hits: Vec<_> = self
            .inner
            .search(&query, k)
            .into_iter()
            .map(|(entry, score)| {
                serde_json::json!({
                    "doc_id": entry.doc_id,
                    "title": entry.title,
                    "score": score,
                })
            })
            .collect();
        serde_json::to_string(&hits).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, JsValue> {
        self.inner
            .to_bytes()
            .map_err(|e| JsValue::from_str(&e.to_string()))
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Index, JsValue> {
        ipi_core::Index::from_bytes(bytes)
            .map(|inner| Self { inner })
            .map_err(|e| JsValue::from_str(&e.to_string()))
    }
}

impl Default for Index {
    fn default() -> Self {
        Self::new()
    }
}
