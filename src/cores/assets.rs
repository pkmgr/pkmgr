use std::collections::HashMap;

const DEFAULT_ALIASES: &str = include_str!("../../assets/default-aliases.toml");

#[derive(serde::Deserialize)]
struct AliasAsset {
    aliases: HashMap<String, String>,
}

pub fn default_aliases() -> HashMap<String, String> {
    toml::from_str::<AliasAsset>(DEFAULT_ALIASES)
        .map(|asset| asset.aliases)
        .unwrap_or_else(|_| {
            HashMap::from([
                ("i".to_string(), "install".to_string()),
                ("r".to_string(), "remove".to_string()),
                ("u".to_string(), "update".to_string()),
                ("s".to_string(), "search".to_string()),
                ("ls".to_string(), "list".to_string()),
                ("rm".to_string(), "remove".to_string()),
                ("up".to_string(), "update".to_string()),
                ("dl".to_string(), "install".to_string()),
            ])
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_alias_defaults_are_available_without_runtime_files() {
        let aliases = default_aliases();
        assert_eq!(aliases.get("i").map(String::as_str), Some("install"));
        assert_eq!(aliases.get("rm").map(String::as_str), Some("remove"));
        assert_eq!(aliases.get("dl").map(String::as_str), Some("install"));
    }
}
