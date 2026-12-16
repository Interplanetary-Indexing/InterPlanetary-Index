pub fn version_note() -> &'static str {
    "ipi-core scaffold"
}

#[cfg(not(target_family = "wasm"))]
mod native {

    use std::path::Path;
    use std::sync::OnceLock;
    use std::vec;

    use ort::value::Tensor;
    use ort::{
        environment::Environment,
        session::{
            Session,
            builder::{GraphOptimizationLevel, SessionBuilder},
        },
    };

    pub const DEFAULT_MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/models/nomic-embed-text-v1.5-fp32.onnx"
    );

    pub const DEFAULT_TOKENIZER_PATH: &str =
        concat!(env!("CARGO_MANIFEST_DIR"), "/models/tokenizer.json");

    #[cfg(target_os = "windows")]
    pub const DEFAULT_ORT_DYLIB_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/models/onnxruntime/onnxruntime.dll"
    );

    #[cfg(not(target_os = "windows"))]
    pub const DEFAULT_ORT_DYLIB_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/models/onnxruntime/libonnxruntime.so"
    );

    static ENV: OnceLock<Environment> = OnceLock::new();

    fn environment() -> Result<&'static Environment> {
        if let Some(env) = ENV.get() {
            return Ok(env);
        }
        let path =
            std::env::var("ORT_DYLIB_PATH").unwrap_or_else(|_| DEFAULT_ORT_DYLIB_PATH.to_string());
        let env = ort::init_from(path)?.build()?;
        Ok(ENV.get_or_init(|| env))
    }

    pub struct EmbeddingModel {
        #[allow(dead_code)]
        session: Session,
        tokenizer: tokenizers::Tokenizer,
    }

    impl EmbeddingModel {
        pub fn load(path: impl AsRef<Path>) -> Result<Self> {
            let env = environment()?;
            let session = Session::builder(env)?
                .with_optimization_level(GraphOptimizationLevel::Level3)?
                .with_intra_threads(4)?
                .commit_from_file(path)?;
            let tokenizer =
                tokenizers::Tokenizer::from_file(DEFAULT_TOKENIZER_PATH).map_err(Error::from)?;
            Ok(Self { session, tokenizer })
        }

        pub fn load_default() -> Result<Self> {
            Self::load(DEFAULT_MODEL_PATH)
        }

        pub fn embed(&mut self, text: &str) -> Result<Vec<i32>> {
            let prefixed = format!("search_query: {text}");
            let encoding = self.tokenizer.encode(prefixed, true)?;

            let ids: Vec<i64> = encoding.get_ids().iter().map(|&x| x as i64).collect();
            let mask: Vec<i64> = encoding
                .get_attention_mask()
                .iter()
                .map(|&x| x as i64)
                .collect();
            let types: Vec<i64> = encoding.get_type_ids().iter().map(|&x| x as i64).collect();

            let shape = vec![1_i64, ids.len() as i64];

            let input_ids = Tensor::from_array((shape.clone(), ids))?;
            let attention_mask = Tensor::from_array((shape.clone(), mask.clone()))?;
            let type_ids = Tensor::from_array((shape.clone(), types))?;

            let outputs = self.session.run(ort::inputs![
                "input_ids" => input_ids,
                "attention_mask" => attention_mask,
                "token_type_ids" => type_ids,
            ])?;

            let (out_shape, data) = outputs["last_hidden_state"].try_extract_tensor::<f32>()?;
            let seq = out_shape[1] as usize;
            let hidden = out_shape[2] as usize;

            let mut pooled = vec![0f32; hidden];
            let mut count = 0f32;
            for (t, &m) in mask.iter().enumerate().take(seq) {
                if m != 0 {
                    let off = t * hidden;
                    for (p, v) in pooled.iter_mut().zip(&data[off..off + hidden]) {
                        *p += *v;
                    }
                    count += 1.0;
                }
            }
            for v in &mut pooled {
                *v /= count;
            }

            let norm = pooled.iter().map(|x| x * x).sum::<f32>().sqrt();
            if norm > 0.0 {
                for x in &mut pooled {
                    *x /= norm;
                }
            }

            let return_vec: Vec<i32> = pooled
                .iter()
                .map(|&x| ((x as f64) * 1_000_000.0).round() as i64 as i32)
                .collect();

            Ok(return_vec)
        }
    }

    #[derive(Debug)]
    pub enum Error {
        Ort(ort::Error),
        OrtDynamic(ort::LoadDynamicError),
        Tokenizer(tokenizers::Error),
    }

    impl std::fmt::Display for Error {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                Error::Ort(e) => std::fmt::Display::fmt(e, f),
                Error::OrtDynamic(e) => std::fmt::Display::fmt(e, f),
                Error::Tokenizer(e) => std::fmt::Display::fmt(e, f),
            }
        }
    }

    impl std::error::Error for Error {}

    impl From<ort::Error> for Error {
        fn from(e: ort::Error) -> Self {
            Error::Ort(e)
        }
    }

    impl From<ort::LoadDynamicError> for Error {
        fn from(e: ort::LoadDynamicError) -> Self {
            Error::OrtDynamic(e)
        }
    }

    impl From<ort::Error<SessionBuilder>> for Error {
        fn from(e: ort::Error<SessionBuilder>) -> Self {
            Error::Ort(e.into())
        }
    }

    impl From<tokenizers::Error> for Error {
        fn from(e: tokenizers::Error) -> Self {
            Error::Tokenizer(e)
        }
    }

    pub type Result<T> = std::result::Result<T, Error>;
}

#[cfg(not(target_family = "wasm"))]
pub use native::*;

#[cfg(target_family = "wasm")]
mod web {
    use std::sync::OnceLock;

    use ort::{
        environment::Environment,
        session::{RunOptions, Session},
        value::Tensor,
    };
    use ort_web::{SyncDirection, ValueExt};

    static ENV: OnceLock<Environment> = OnceLock::new();

    async fn environment() -> Result<Environment> {
        if let Some(env) = ENV.get() {
            return Ok(env.clone());
        }
        let _ = ort::set_api(ort_web::api(ort_web::FEATURE_NONE).await?);
        let env = ort::init().build()?;
        Ok(ENV.get_or_init(|| env).clone())
    }

    pub struct EmbeddingModel {
        session: Session,
        tokenizer: tokenizers::Tokenizer,
    }

    impl EmbeddingModel {
        pub async fn load(model_bytes: &[u8], tokenizer_bytes: &[u8]) -> Result<Self> {
            let env = environment().await?;
            let session = Session::builder(&env)?
                .commit_from_memory(model_bytes)
                .await?;
            let tokenizer =
                tokenizers::Tokenizer::from_bytes(tokenizer_bytes).map_err(Error::from)?;
            Ok(Self { session, tokenizer })
        }

        pub async fn embed(&mut self, text: &str) -> Result<Vec<i32>> {
            let prefixed = format!("search_query: {text}");
            let encoding = self.tokenizer.encode(prefixed, true)?;

            let ids: Vec<i64> = encoding.get_ids().iter().map(|&x| x as i64).collect();
            let mask: Vec<i64> = encoding
                .get_attention_mask()
                .iter()
                .map(|&x| x as i64)
                .collect();
            let types: Vec<i64> = encoding.get_type_ids().iter().map(|&x| x as i64).collect();

            let shape = vec![1_i64, ids.len() as i64];
            let input_ids = Tensor::from_array((shape.clone(), ids))?;
            let attention_mask = Tensor::from_array((shape.clone(), mask.clone()))?;
            let type_ids = Tensor::from_array((shape, types))?;

            let options = RunOptions::new()?;
            let mut outputs = self
                .session
                .run_async(
                    ort::inputs![
                        "input_ids" => input_ids,
                        "attention_mask" => attention_mask,
                        "token_type_ids" => type_ids,
                    ],
                    &options,
                )
                .await?;

            let mut hidden = outputs
                .remove("last_hidden_state")
                .expect("missing `last_hidden_state` output");
            hidden.sync(SyncDirection::Rust).await?;
            let (out_shape, data) = hidden.try_extract_tensor::<f32>()?;

            let seq = out_shape[1] as usize;
            let width = out_shape[2] as usize;
            let mut pooled = vec![0f32; width];
            let mut count = 0f32;
            for (t, &m) in mask.iter().enumerate().take(seq) {
                if m != 0 {
                    let off = t * width;
                    for (p, v) in pooled.iter_mut().zip(&data[off..off + width]) {
                        *p += *v;
                    }
                    count += 1.0;
                }
            }
            for v in &mut pooled {
                *v /= count;
            }

            let norm = pooled.iter().map(|x| x * x).sum::<f32>().sqrt();
            if norm > 0.0 {
                for x in &mut pooled {
                    *x /= norm;
                }
            }

            Ok(pooled
                .iter()
                .map(|&x| ((x as f64) * 1_000_000.0).round() as i64 as i32)
                .collect())
        }
    }

    #[derive(Debug)]
    pub enum Error {
        Ort(ort::Error),
        Web(ort_web::Error),
        Tokenizer(tokenizers::Error),
    }

    impl std::fmt::Display for Error {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                Error::Ort(e) => std::fmt::Display::fmt(e, f),
                Error::Web(e) => std::fmt::Display::fmt(e, f),
                Error::Tokenizer(e) => std::fmt::Display::fmt(e, f),
            }
        }
    }

    impl std::error::Error for Error {}

    impl From<ort::Error> for Error {
        fn from(e: ort::Error) -> Self {
            Error::Ort(e)
        }
    }

    impl From<ort_web::Error> for Error {
        fn from(e: ort_web::Error) -> Self {
            Error::Web(e)
        }
    }

    impl From<tokenizers::Error> for Error {
        fn from(e: tokenizers::Error) -> Self {
            Error::Tokenizer(e)
        }
    }

    pub type Result<T> = std::result::Result<T, Error>;
}

#[cfg(target_family = "wasm")]
pub use web::*;

#[cfg(test)]
mod tests {
    #[test]
    fn version_note_is_stable() {
        assert_eq!(super::version_note(), "ipi-core scaffold");
    }

    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn loads_and_embeds() {
        use std::path::Path;

        if !Path::new(super::DEFAULT_MODEL_PATH).exists()
            || !Path::new(super::DEFAULT_TOKENIZER_PATH).exists()
            || !Path::new(super::DEFAULT_ORT_DYLIB_PATH).exists()
        {
            eprintln!("model assets not present; skipping inference test");
            return;
        }

        let mut model = super::EmbeddingModel::load_default().expect("load model");
        let first = model.embed("hello").expect("embed");
        let second = model.embed("hello").expect("embed");

        assert_eq!(first.len(), 768);
        assert_eq!(first, second, "embedding should be deterministic");
    }
}
