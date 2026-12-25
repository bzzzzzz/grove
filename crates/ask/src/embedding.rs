//! What a text means, as a vector, by a model that Ollama runs on this computer. Two texts that say the same thing in
//! other words, or in another language, get vectors that lie close.

use crate::{Failure, ollama};
use std::time::Duration;

/// How a family of models wants to be asked, and what its answers are worth.
struct Manner {
    /// How the model's name begins.
    name: &'static str,
    /// What is written before a question.
    question: &'static str,
    /// What is written before the heading of a passage, and before the passage.
    passage: (&'static str, &'static str),
    /// How like a passage has to be for it to be an answer. What has nothing to do with a question comes below.
    near: f32,
}

const MANNERS: [Manner; 3] = [
    Manner {
        name: "embeddinggemma",
        question: "task: search result | query: ",
        passage: ("title: ", " | text: "),
        near: 0.35,
    },
    Manner {
        name: "qwen3-embedding",
        question: "Instruct: Given a search query, retrieve the notes that answer it\nQuery:",
        passage: ("", "\n"),
        near: 0.45,
    },
    Manner {
        name: "",
        question: "",
        passage: ("", "\n"),
        near: 0.45,
    },
];

pub struct Embedder {
    model: ollama::Model,
    manner: &'static Manner,
}

impl Embedder {
    /// The model of that name, unless it is one that Ollama asks its servers about. Waits no longer than this for each
    /// answer.
    pub fn find(name: &str, patience: Duration) -> Result<Embedder, Failure> {
        let manner = MANNERS.iter().find(|manner| name.trim().starts_with(manner.name));
        Ok(Embedder {
            model: ollama::Model::find_within(name, patience)?,
            manner: manner.unwrap_or(&MANNERS[2]),
        })
    }

    pub fn embed_question(&self, text: &str) -> Result<Vec<f32>, Failure> {
        let mut vectors = self.model.embed(&[format!("{}{text}", self.manner.question)])?;
        Ok(vectors.swap_remove(0))
    }

    /// The vectors of passages under one heading.
    pub fn embed_passages(&self, heading: &str, passages: &[String]) -> Result<Vec<Vec<f32>>, Failure> {
        let (before, between) = self.manner.passage;
        let texts: Vec<String> = passages
            .iter()
            .map(|passage| format!("{before}{heading}{between}{passage}"))
            .collect();
        self.model.embed(&texts)
    }

    /// How like a passage has to be to a question, as the cosine of their vectors, to be an answer.
    pub fn near(&self) -> f32 {
        self.manner.near
    }
}
