#![cfg(target_arch = "wasm32")]

use wasm_bindgen::prelude::*;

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

    pub fn len(&self) -> usize {
        self.inner.len()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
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
