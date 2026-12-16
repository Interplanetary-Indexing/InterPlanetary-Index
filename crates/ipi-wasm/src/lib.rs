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

    pub async fn embed(&mut self, text: &str) -> Result<Vec<i32>, JsValue> {
        self.inner
            .embed(text)
            .await
            .map_err(|e| JsValue::from_str(&e.to_string()))
    }
}
