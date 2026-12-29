//! The two halves of the model: one looks at photos, the other reads what someone searches for.
//! Each takes a lot of memory, so they are opened when they are needed and dropped afterwards.
use crate::{bad, picture, tokens::{self, Tokens}, unit, ModelFile, TEXT, TOKENS, VISION};
use image::RgbaImage;
use rten::{Model, ModelOptions, NodeId, RunOptions, ThreadPool, Value};
use rten_tensor::{prelude::*, Tensor};
use std::io;
use std::path::Path;
use std::sync::Arc;

struct Half { model: Model, input: NodeId, output: NodeId, threads: Arc<ThreadPool> }

impl Half {
    fn open(folder: &Path, file: &ModelFile) -> io::Result<Half> {
        let model = ModelOptions::with_all_ops().load(file.read(folder)?).map_err(|e| bad(format!("{}: {e}", file.name)))?;
        let input = *model.input_ids().first().ok_or_else(|| bad("the model takes nothing"))?;
        let output = model.node_id("pooler_output").map_err(|e| bad(e.to_string()))?;
        Ok(Half { model, input, output, threads: Arc::new(ThreadPool::with_num_threads(threads())) })
    }

    fn run(&self, input: Value) -> io::Result<Vec<f32>> {
        let how = RunOptions::default().with_thread_pool(Some(self.threads.clone()));
        let out = self.model.run(vec![(self.input, input.into())], &[self.output], Some(how)).map_err(|e| bad(e.to_string()))?;
        let out: Tensor<f32> = out.into_iter().next().ok_or_else(|| bad("the model gave nothing"))?.try_into().map_err(|_| bad("the model gave something else"))?;
        unit(out.to_vec())
    }
}

/// Half of the computer at most, so that the window and other apps stay quick.
fn threads() -> usize { std::thread::available_parallelism().map_or(1, |n| n.get() / 2).clamp(1, 4) }

/// Looks at photos.
pub struct Eyes(Half);
impl Eyes {
    pub fn open(folder: &Path) -> io::Result<Eyes> { Ok(Eyes(Half::open(folder, &VISION)?)) }
    /// What is in the photo, as `SIZE` numbers. A few hundred pixels are enough.
    pub fn look(&self, photo: &RgbaImage) -> io::Result<Vec<f32>> {
        let pixels = picture::prepared(photo).ok_or_else(|| bad("the photo has no pixels"))?;
        self.0.run(Tensor::from_data(&[1, 3, picture::SIDE, picture::SIDE], pixels).into())
    }
}

/// Reads what someone searches for.
pub struct Reader { half: Half, tokens: Tokens }
impl Reader {
    pub fn open(folder: &Path) -> io::Result<Reader> { Ok(Reader { tokens: Tokens::new(&TOKENS.read(folder)?)?, half: Half::open(folder, &TEXT)? }) }
    /// What the text means, as `SIZE` numbers.
    pub fn read(&self, text: &str) -> io::Result<Vec<f32>> { self.half.run(Tensor::from_data(&[1, tokens::LENGTH], self.tokens.numbers(text)).into()) }
    /// For tests: the numbers of a text's parts.
    #[doc(hidden)]
    pub fn numbers(&self, text: &str) -> Vec<i32> { self.tokens.numbers(text) }
}
