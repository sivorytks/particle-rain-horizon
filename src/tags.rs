//! The common (`c:`) tags, which the game has no data for: their members as Fabric API 0.170.0
//! for 26.3 lists them.

use std::collections::BTreeMap;
use std::sync::OnceLock;

#[derive(serde::Deserialize)]
struct Tables {
    biome: BTreeMap<String, Vec<String>>,
    block: BTreeMap<String, Vec<String>>,
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| {
        serde_json::from_str(include_str!("common_tags.json")).unwrap_or(Tables {
            biome: BTreeMap::new(),
            block: BTreeMap::new(),
        })
    })
}

pub fn biome(tag: &str, id: &str) -> bool {
    tables().biome.get(tag).is_some_and(|ids| ids.iter().any(|i| i == id))
}

pub fn block(tag: &str, id: &str) -> bool {
    tables().block.get(tag).is_some_and(|ids| ids.iter().any(|i| i == id))
}

/// The game's tag that means the same as a common biome tag.
pub fn biome_alias(tag: &str) -> &str {
    if tag == "c:in_overworld" { "minecraft:is_overworld" } else { tag }
}

/// Every biome tag there is a name for.
pub fn biome_tags() -> impl Iterator<Item = &'static str> {
    include_str!("biome_tags.txt")
        .lines()
        .chain(["c:in_overworld"])
        .chain(tables().biome.keys().map(String::as_str))
}

pub fn block_tags() -> impl Iterator<Item = &'static str> {
    tables().block.keys().map(String::as_str)
}

#[cfg(test)]
mod tests {
    #[test]
    fn common_tags_are_there() {
        assert!(super::biome("c:is_wet", "minecraft:swamp"));
        assert!(super::block("c:glass_panes", "minecraft:glass_pane"));
        assert!(super::block("c:sandstone_blocks", "minecraft:sandstone"));
        assert!(!super::biome("c:is_wet", "minecraft:desert"));
    }
}
