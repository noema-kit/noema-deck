//! What was said in a Claude Code session: the text of its `user` and
//! `assistant` records. A person's message is a string, or blocks of text
//! and pictures; an agent's is blocks, of which only the text is what it
//! said. Records Claude Code wrote for itself are marked `isMeta`.

use std::{fs::File, path::Path};

use serde::Deserialize;

use super::Claude;
use crate::{
    agent::records::lines,
    search::{Said, Search},
};

impl Search for Claude {
    fn said(&self, record: &Path) -> Said {
        read(record)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    #[serde(default)]
    is_meta: bool,
    message: Message,
}

#[derive(Deserialize)]
struct Message {
    content: Content,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Content {
    Text(String),
    Blocks(Vec<Block>),
}

#[derive(Deserialize)]
struct Block {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
}

fn read(path: &Path) -> Said {
    let id = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default();
    let mut said = Said::of(id);
    let Ok(file) = File::open(path) else { return said };
    lines(file, usize::MAX, &["\"type\":\"user\"", "\"type\":\"assistant\""], |text| {
        let Ok(Line { is_meta: false, message }) = serde_json::from_str(text) else { return };
        match message.content {
            Content::Text(text) => said.add(&text),
            Content::Blocks(blocks) => {
                let texts = blocks.into_iter().filter(|block| block.kind == "text");
                texts.filter_map(|block| block.text).for_each(|text| said.add(&text));
            }
        }
    });
    said
}
