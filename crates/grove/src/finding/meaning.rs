//! Vectors of texts, and how near they are to a question's.

use crate::cli::By;
use crate::config::Config;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use typed_graph_ask::Embedder;

/// How long a search that wasn't asked for meaning waits for the model, which may have to be loaded first.
const PATIENCE: Duration = Duration::from_secs(4);
const PATIENCE_WHEN_ASKED: Duration = Duration::from_secs(60);
/// How near the nearest a record has to be: where one is plainly meant, the others aren't.
const OF_BEST: f32 = 0.8;

const NO_MODEL: &str = "no model is named for searching by meaning. Get one that runs on this computer, with \
     ollama pull embeddinggemma, and name it in ~/.config/typed-graph/config.toml:\n\n[search]\nmodel = \
     \"embeddinggemma\"";

/// What the text of a search means.
pub enum Meant {
    /// Only words were asked for.
    Unasked,
    /// No model is named, which is no fault unless meaning was asked for.
    NoModel(String),
    Failed(String),
    Said(Question),
}

pub struct Question {
    pub model: String,
    vector: Vec<f32>,
    near: f32,
}

impl Meant {
    /// Asks the model that the configuration names.
    pub fn ask(home: &Path, text: &str, by: Option<By>) -> Meant {
        if by == Some(By::Words) || text.trim().is_empty() {
            return Meant::Unasked;
        }
        let config = match Config::read(home) {
            Ok(config) => config,
            Err(why) => return Meant::Failed(why.to_string()),
        };
        let Some(model) = config.search_model() else {
            return Meant::NoModel(NO_MODEL.to_owned());
        };
        let patience = if by.is_some() { PATIENCE_WHEN_ASKED } else { PATIENCE };
        let asked =
            Embedder::find(model, patience).and_then(|embedder| Ok((embedder.embed_question(text)?, embedder.near())));
        match asked {
            Ok((vector, near)) => Meant::Said(Question {
                model: model.to_owned(),
                vector: of_length_one(vector),
                near,
            }),
            Err(why) => Meant::Failed(why.to_string()),
        }
    }
}

impl Question {
    /// Of these records, those that are near, nearest first. `vectors` are each record's.
    pub fn rank(&self, vectors: &[Vec<Arc<Vectors>>], records: &[usize]) -> Vec<usize> {
        let nearness = |idx: &usize| {
            let each = vectors[*idx]
                .iter()
                .filter_map(|vectors| vectors.nearness(&self.vector));
            each.max_by(f32::total_cmp).map(|near| (near, *idx))
        };
        let mut found: Vec<(f32, usize)> = records.iter().filter_map(nearness).collect();
        found.sort_by(|(a, _), (b, _)| b.total_cmp(a));
        let best = found.first().map_or(0.0, |(near, _)| *near);
        let least = self.near.max(best * OF_BEST);
        found
            .into_iter()
            .take_while(|(near, _)| *near >= least)
            .map(|(_, idx)| idx)
            .collect()
    }
}

/// The vectors of a text's passages, as they are on disk: how many numbers each has, in four bytes, then for each what
/// its numbers are to be multiplied by, in four bytes, and the numbers, a byte each. That is a quarter of what they
/// were, and as good for telling what is near.
pub struct Vectors(Vec<u8>);

const HEAD: usize = 4;

impl Vectors {
    pub fn new(vectors: Vec<Vec<f32>>) -> Vectors {
        let width = vectors.first().map_or(0, Vec::len);
        let mut bytes = u32::try_from(width).unwrap_or(0).to_le_bytes().to_vec();
        for vector in vectors.into_iter().filter(|vector| vector.len() == width) {
            let vector = of_length_one(vector);
            let largest = vector.iter().fold(f32::MIN_POSITIVE, |most, n| most.max(n.abs()));
            let step = largest / f32::from(i8::MAX);
            bytes.extend(step.to_le_bytes());
            #[expect(clippy::cast_possible_truncation, reason = "at most the largest there is")]
            bytes.extend(vector.iter().flat_map(|n| ((n / step).round() as i8).to_le_bytes()));
        }
        Vectors(bytes)
    }

    /// `None` for what isn't whole.
    pub fn parse(bytes: Vec<u8>) -> Option<Vectors> {
        let vectors = Vectors(bytes);
        let (width, rest) = vectors.parts()?;
        let is_whole = if width == 0 {
            rest.is_empty()
        } else {
            rest.len().is_multiple_of(HEAD + width)
        };
        is_whole.then_some(vectors)
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    fn parts(&self) -> Option<(usize, &[u8])> {
        let (width, rest) = self.0.split_first_chunk::<HEAD>()?;
        Some((u32::from_le_bytes(*width) as usize, rest))
    }

    /// The cosine of the nearest of them and a vector of length one.
    fn nearness(&self, to: &[f32]) -> Option<f32> {
        let (width, rest) = self.parts()?;
        if width != to.len() || width == 0 {
            return None;
        }
        let cosines = rest.chunks_exact(HEAD + width).filter_map(|vector| {
            let (step, numbers) = vector.split_first_chunk::<HEAD>()?;
            let sum: f32 = numbers
                .iter()
                .zip(to)
                .map(|(n, to)| f32::from(n.cast_signed()) * to)
                .sum();
            Some(sum * f32::from_le_bytes(*step))
        });
        cosines.max_by(f32::total_cmp)
    }
}

fn of_length_one(mut vector: Vec<f32>) -> Vec<f32> {
    let length = vector.iter().map(|n| n * n).sum::<f32>().sqrt();
    if length > 0.0 {
        vector.iter_mut().for_each(|n| *n /= length);
    }
    vector
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    fn question(vector: &[f32]) -> Question {
        Question {
            model: "m".into(),
            vector: of_length_one(vector.to_vec()),
            near: 0.35,
        }
    }

    #[gtest]
    fn the_nearest_comes_first_and_what_is_far_is_left_out() {
        let of = |vectors: &[&[f32]]| {
            let vectors = Vectors::new(vectors.iter().map(|vector| vector.to_vec()).collect());
            vec![Arc::new(Vectors::parse(vectors.bytes().to_vec()).expect("whole"))]
        };
        let records = [
            of(&[&[0.0, 1.0]]),
            of(&[&[0.0, 1.0], &[9.0, 1.0]]),
            of(&[&[1.0, 0.0]]),
            of(&[]),
            Vec::new(),
        ];

        let found = question(&[1.0, 0.0]).rank(&records, &[0, 1, 2, 3, 4]);

        expect_eq!(found, [2, 1]);
        expect_eq!(question(&[1.0, 0.0]).rank(&records, &[0, 3]), [0; 0]);
        // Another model's.
        expect_eq!(question(&[1.0, 0.0, 0.0]).rank(&records, &[0, 1, 2]), [0; 0]);
    }

    #[gtest]
    fn a_file_that_is_cut_short_is_not_read() {
        let whole = Vectors::new(vec![vec![1.0, 2.0, 3.0]]).0;

        expect_that!(Vectors::parse(whole[..whole.len() - 1].to_vec()).is_none(), eq(true));
        expect_that!(Vectors::parse(Vec::new()).is_none(), eq(true));
    }
}
