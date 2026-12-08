#![forbid(unsafe_code)]
//! SigmaOS-aliases: real shell-alias management.
//!
//! Parses and edits `alias name='value'` lines in shell rc files
//! (`~/.bashrc`, `~/.zshrc`, `~/.config/fish/config.fish`), stores
//! SigmaOS-managed aliases in a dedicated file, and can install a
//! source-line into the user's rc file.
//!
//! Env overrides (tests):
//!   SIGMAOS_ALIASES_DIR   — state dir (default ~/.config/sigmaos)
//!   SIGMAOS_SHELL_RC      — rc file to edit (default ~/.bashrc)

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// An alias entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alias {
    pub name: String,
    pub value: String,
}

/// Errors surfaced by alias operations.
#[derive(Debug)]
pub enum AliasError {
    Io(std::io::Error),
    InvalidName(String),
    NotFound(String),
}

impl fmt::Display for AliasError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "{e}"),
            Self::InvalidName(n) => write!(f, "invalid alias name: {n}"),
            Self::NotFound(n) => write!(f, "alias not found: {n}"),
        }
    }
}

impl std::error::Error for AliasError {}

impl From<std::io::Error> for AliasError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

/// Validate an alias name: POSIX shell name rules (letters, digits,
/// underscore; not starting with a digit).
pub fn valid_alias_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Parse `alias` lines from shell rc content.
///
/// Handles `alias name='value'`, `alias name="value"`, and
/// `alias name=value` (unquoted). `alias` with no args lists names.
pub fn parse_aliases(content: &str) -> Vec<Alias> {
    let mut out = Vec::new();
    for line in content.lines() {
        let t = line.trim();
        let Some(rest) = t.strip_prefix("alias ") else {
            continue;
        };
        if let Some((name, value)) = parse_alias_assignment(rest) {
            out.push(Alias { name, value });
        }
    }
    out
}

fn parse_alias_assignment(s: &str) -> Option<(String, String)> {
    let eq = s.find('=')?;
    let name = s[..eq].trim().to_string();
    if !valid_alias_name(&name) {
        return None;
    }
    let raw = s[eq + 1..].trim();
    // Strip one layer of matching quotes.
    let value = if raw.len() >= 2 {
        let b = raw.as_bytes();
        if (b[0] == b'\'' && b[raw.len() - 1] == b'\'')
            || (b[0] == b'"' && b[raw.len() - 1] == b'"')
        {
            raw[1..raw.len() - 1].replace("'\\''", "'")
        } else {
            raw.to_string()
        }
    } else {
        raw.to_string()
    };
    Some((name, value))
}

/// Render an alias as a shell line.
pub fn render_alias(a: &Alias) -> String {
    // Single-quote the value, escaping embedded single quotes.
    let escaped = a.value.replace('\'', "'\\''");
    format!("alias {}='{}'", a.name, escaped)
}

/// Parse a line of aliases.sh content into a map (last wins).
pub fn parse_alias_file(content: &str) -> BTreeMap<String, Alias> {
    let mut map = BTreeMap::new();
    for a in parse_aliases(content) {
        map.insert(a.name.clone(), a);
    }
    map
}

fn state_dir() -> PathBuf {
    std::env::var_os("SIGMAOS_ALIASES_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".config/sigmaos")))
        .unwrap_or_else(|| PathBuf::from("/tmp/sigmaos-aliases"))
}

fn aliases_file() -> PathBuf {
    state_dir().join("aliases.sh")
}

/// Load managed aliases from the aliases.sh state file.
pub fn load() -> Result<BTreeMap<String, Alias>, AliasError> {
    let path = aliases_file();
    match fs::read_to_string(&path) {
        Ok(text) => Ok(parse_alias_file(&text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(AliasError::Io(e)),
    }
}

fn save(map: &BTreeMap<String, Alias>) -> Result<(), AliasError> {
    let path = aliases_file();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut body = String::from("# SigmaOS-managed aliases — do not edit by hand.\n");
    for a in map.values() {
        body.push_str(&render_alias(a));
        body.push('\n');
    }
    // Atomic write: tmp + rename.
    let tmp = path.with_extension("sh.tmp");
    fs::write(&tmp, body)?;
    fs::rename(&tmp, &path)?;
    Ok(())
}

/// Define (or redefine) an alias in the managed file.
pub fn set(name: &str, value: &str) -> Result<(), AliasError> {
    if !valid_alias_name(name) {
        return Err(AliasError::InvalidName(name.to_string()));
    }
    let mut map = load()?;
    map.insert(
        name.to_string(),
        Alias {
            name: name.to_string(),
            value: value.to_string(),
        },
    );
    save(&map)
}

/// Remove an alias from the managed file.
pub fn unset(name: &str) -> Result<(), AliasError> {
    let mut map = load()?;
    if map.remove(name).is_none() {
        return Err(AliasError::NotFound(name.to_string()));
    }
    save(&map)
}

/// All managed aliases, sorted by name.
pub fn list() -> Result<Vec<Alias>, AliasError> {
    Ok(load()?.into_values().collect())
}

/// Merge aliases found in an rc file (e.g. ~/.bashrc) with the
/// managed set. rc-file entries take precedence.
pub fn merged_with_rc(rc_path: Option<&Path>) -> Result<Vec<Alias>, AliasError> {
    let path = rc_path
        .map(Path::to_path_buf)
        .or_else(|| std::env::var_os("SIGMAOS_SHELL_RC").map(PathBuf::from))
        .unwrap_or_else(|| {
            std::env::var_os("HOME")
                .map(|h| Path::new(&h).join(".bashrc"))
                .unwrap_or_else(|| PathBuf::from(".bashrc"))
        });
    let mut map = load()?;
    if let Ok(text) = fs::read_to_string(&path) {
        for a in parse_aliases(&text) {
            map.insert(a.name.clone(), a);
        }
    }
    Ok(map.into_values().collect())
}

/// Install a managed-aliases source line into an rc file if absent.
/// Returns true if the line was added.
pub fn install_rc_source(rc_path: Option<&Path>) -> Result<bool, AliasError> {
    let path = rc_path
        .map(Path::to_path_buf)
        .or_else(|| std::env::var_os("SIGMAOS_SHELL_RC").map(PathBuf::from))
        .unwrap_or_else(|| {
            std::env::var_os("HOME")
                .map(|h| Path::new(&h).join(".bashrc"))
                .unwrap_or_else(|| PathBuf::from(".bashrc"))
        });
    let marker = "# >>> sigmaos aliases >>>";
    let line = format!(
        "[ -f {}/aliases.sh ] && . {}/aliases.sh",
        state_dir().display(),
        state_dir().display()
    );
    let existing = fs::read_to_string(&path).unwrap_or_default();
    if existing.contains(marker) || existing.contains(&line) {
        return Ok(false);
    }
    let mut out = existing;
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(marker);
    out.push('\n');
    out.push_str(&line);
    out.push('\n');
    out.push_str("# <<< sigmaos aliases <<<\n");
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&path, out)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "sigmaos-aliases-test-{}-{}",
            tag,
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn test_parse_aliases_variants() {
        let rc = "# comment\nalias ll='ls -la'\nalias gs=\"git status\"\nalias x=y\nalias bad name='v'\nalias 9bad='v'\n";
        let a = parse_aliases(rc);
        assert_eq!(a.len(), 3);
        assert_eq!(a[0].name, "ll");
        assert_eq!(a[0].value, "ls -la");
        assert_eq!(a[1].value, "git status");
        assert_eq!(a[2].value, "y");
    }

    #[test]
    fn test_render_roundtrip() {
        let a = Alias {
            name: "gco".into(),
            value: "git checkout 'main'".into(),
        };
        let line = render_alias(&a);
        let parsed = parse_aliases(&line);
        assert_eq!(parsed[0].name, "gco");
        assert_eq!(parsed[0].value, "git checkout 'main'");
    }

    #[test]
    fn test_set_list_unset() {
        let d = tmpdir("crud");
        std::env::set_var("SIGMAOS_ALIASES_DIR", &d);
        set("ll", "ls -la").unwrap();
        set("gs", "git status").unwrap();
        let all = list().unwrap();
        assert_eq!(all.len(), 2);
        unset("ll").unwrap();
        assert_eq!(list().unwrap().len(), 1);
        assert!(unset("nope").is_err());
        assert!(set("bad name", "x").is_err());
        std::env::remove_var("SIGMAOS_ALIASES_DIR");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn test_install_rc_source_idempotent() {
        let d = tmpdir("rc");
        let rc = d.join("rc.sh");
        fs::write(&rc, "export FOO=1\n").unwrap();
        assert!(install_rc_source(Some(&rc)).unwrap());
        assert!(!install_rc_source(Some(&rc)).unwrap());
        let text = fs::read_to_string(&rc).unwrap();
        assert!(text.contains("sigmaos aliases"));
        assert!(text.contains("aliases.sh"));
        let _ = fs::remove_dir_all(&d);
    }
}
