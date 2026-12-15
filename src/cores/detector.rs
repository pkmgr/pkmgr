use std::collections::HashMap;

#[derive(Debug)]
pub struct SymlinkDetector {
    language_map: HashMap<&'static str, &'static str>,
}

impl SymlinkDetector {
    pub fn new() -> Self {
        let mut language_map = HashMap::new();

        // Python
        language_map.insert("python", "python");
        language_map.insert("python3", "python");
        language_map.insert("pip", "python");
        language_map.insert("pip3", "python");

        // Node.js
        language_map.insert("node", "node");
        language_map.insert("npm", "node");
        language_map.insert("npx", "node");
        language_map.insert("yarn", "node");

        // Ruby
        language_map.insert("ruby", "ruby");
        language_map.insert("gem", "ruby");
        language_map.insert("bundle", "ruby");
        language_map.insert("irb", "ruby");

        // Rust
        language_map.insert("cargo", "rust");
        language_map.insert("rustc", "rust");
        language_map.insert("rustup", "rust");

        // Go
        language_map.insert("go", "go");
        language_map.insert("gofmt", "go");

        // Java
        language_map.insert("java", "java");
        language_map.insert("javac", "java");
        language_map.insert("jar", "java");

        // .NET
        language_map.insert("dotnet", "dotnet");

        // PHP
        language_map.insert("php", "php");
        language_map.insert("composer", "php");

        language_map.insert("perl", "perl");
        language_map.insert("cpan", "perl");
        language_map.insert("cpanm", "perl");
        language_map.insert("lua", "lua");
        language_map.insert("luarocks", "lua");

        Self { language_map }
    }

    pub fn detect_language(&self, program_name: &str) -> Option<&'static str> {
        // Skip if this is the actual pkmgr binary
        if program_name == "pkmgr" {
            return None;
        }

        self.language_map.get(program_name).copied()
    }

    pub fn is_language_command(&self, program_name: &str) -> bool {
        self.detect_language(program_name).is_some()
    }
}

impl Default for SymlinkDetector {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_command_aliases_resolve_to_their_runtime() {
        let detector = SymlinkDetector::new();
        for (command, language) in [
            ("python", "python"),
            ("python3", "python"),
            ("pip", "python"),
            ("pip3", "python"),
            ("node", "node"),
            ("npm", "node"),
            ("npx", "node"),
            ("yarn", "node"),
            ("ruby", "ruby"),
            ("gem", "ruby"),
            ("bundle", "ruby"),
            ("irb", "ruby"),
            ("cargo", "rust"),
            ("rustc", "rust"),
            ("rustup", "rust"),
            ("go", "go"),
            ("gofmt", "go"),
            ("java", "java"),
            ("javac", "java"),
            ("jar", "java"),
            ("dotnet", "dotnet"),
            ("php", "php"),
            ("composer", "php"),
            ("perl", "perl"),
            ("cpan", "perl"),
            ("cpanm", "perl"),
            ("lua", "lua"),
            ("luarocks", "lua"),
        ] {
            assert_eq!(
                detector.detect_language(command),
                Some(language),
                "{command}"
            );
            assert!(detector.is_language_command(command), "{command}");
        }
        for command in ["pkmgr", "cargo-extra", "python2", "unknown"] {
            assert_eq!(detector.detect_language(command), None, "{command}");
            assert!(!detector.is_language_command(command), "{command}");
        }
        assert_eq!(
            SymlinkDetector::default().detect_language("python"),
            Some("python")
        );
    }
}
