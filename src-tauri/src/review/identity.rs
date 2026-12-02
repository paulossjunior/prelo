//! Identidade local (research.md R6, FR-005): o nome de exibição fica em
//! `<config do sistema>/Prelo/settings.json`, fora do projeto, e é lido pelo núcleo. A
//! interface nunca informa o autor de uma ação: todo comando de comentário usa este nome.
//!
//! O arquivo é entrada não confiável: malformado, grande demais ou com nome inválido vale como
//! "sem nome", sem pânico; campos desconhecidos são preservados ao regravar.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

/// Teto do arquivo de preferências.
pub const MAX_SETTINGS_BYTES: u64 = 1024 * 1024;

/// Preferências do app.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Settings {
    display_name: Option<String>,
    /// Outros campos, preservados.
    extra: Map<String, Value>,
}

/// Nome recusado (`invalid_name`): vazio, mais de 100 caracteres ou com caractere de controle.
#[derive(Debug)]
pub enum IdentityError {
    InvalidName,
    Io(std::io::Error),
}

impl Settings {
    pub fn display_name(&self) -> Option<&str> {
        self.display_name.as_deref()
    }
}

/// `<config>/Prelo/settings.json`, se o sistema tem pasta de configuração.
pub fn settings_path() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("Prelo").join("settings.json"))
}

/// Nome aparado e válido (1–100 caracteres, sem controle), ou `None`.
pub fn clean_name(name: &str) -> Option<String> {
    let name = name.trim();
    super::file::is_name(name).then(|| name.to_owned())
}

/// Lê as preferências. Nunca falha.
pub fn load(path: &Path) -> Settings {
    let Some(Value::Object(mut map)) =
        read_limited(path).and_then(|b| serde_json::from_slice(&b).ok())
    else {
        return Settings::default();
    };
    let display_name = match map.remove("displayName") {
        Some(Value::String(name)) => clean_name(&name).filter(|clean| *clean == name),
        _ => None,
    };
    Settings {
        display_name,
        extra: map,
    }
}

/// Bytes do arquivo, se é um arquivo comum de até [`MAX_SETTINGS_BYTES`].
fn read_limited(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() || meta.len() > MAX_SETTINGS_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_SETTINGS_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= MAX_SETTINGS_BYTES).then_some(bytes)
}

/// Grava o nome (sem espaços nas pontas) preservando o resto do arquivo.
pub fn set_display_name(path: &Path, name: &str) -> Result<Settings, IdentityError> {
    use std::io::Write;

    let name = clean_name(name).ok_or(IdentityError::InvalidName)?;
    let mut settings = load(path);
    settings.display_name = Some(name.clone());

    let mut map = settings.extra.clone();
    map.insert("displayName".into(), Value::String(name));
    let mut bytes = serde_json::to_vec_pretty(&Value::Object(map)).expect("JSON");
    bytes.push(b'\n');

    let dir = path.parent().expect("caminho com pasta");
    std::fs::create_dir_all(dir).map_err(IdentityError::Io)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(IdentityError::Io)?;
    tmp.write_all(&bytes).map_err(IdentityError::Io)?;
    tmp.as_file().sync_all().map_err(IdentityError::Io)?;
    tmp.persist(path).map_err(|e| IdentityError::Io(e.error))?;
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn path(dir: &TempDir) -> PathBuf {
        dir.path().join("Prelo").join("settings.json")
    }

    #[test]
    fn missing_file_has_no_name() {
        let dir = TempDir::new().unwrap();
        assert_eq!(load(&path(&dir)).display_name(), None);
    }

    #[test]
    fn set_and_read_back_trimmed() {
        let dir = TempDir::new().unwrap();
        let saved = set_display_name(&path(&dir), "  Ana Souza  ").unwrap();
        assert_eq!(saved.display_name(), Some("Ana Souza"));
        assert_eq!(load(&path(&dir)).display_name(), Some("Ana Souza"));
        let json: Value = serde_json::from_slice(&fs::read(path(&dir)).unwrap()).unwrap();
        assert_eq!(json["displayName"], "Ana Souza");
    }

    #[test]
    fn invalid_names_are_refused_without_writing() {
        let dir = TempDir::new().unwrap();
        for name in ["", "   ", &"N".repeat(101), "Ana\u{7}", "Ana\nSouza"] {
            assert!(
                matches!(
                    set_display_name(&path(&dir), name),
                    Err(IdentityError::InvalidName)
                ),
                "{name:?}"
            );
        }
        assert!(!path(&dir).exists());
        // 100 caracteres (não bytes) é o limite.
        assert!(set_display_name(&path(&dir), &"é".repeat(100)).is_ok());
    }

    #[test]
    fn unknown_fields_are_preserved() {
        let dir = TempDir::new().unwrap();
        fs::create_dir_all(path(&dir).parent().unwrap()).unwrap();
        fs::write(path(&dir), r#"{"tema":"escuro","displayName":"Ana"}"#).unwrap();
        set_display_name(&path(&dir), "Bruno").unwrap();
        let json: Value = serde_json::from_slice(&fs::read(path(&dir)).unwrap()).unwrap();
        assert_eq!(json["tema"], "escuro");
        assert_eq!(json["displayName"], "Bruno");
    }

    #[test]
    fn malformed_settings_mean_no_name() {
        let dir = TempDir::new().unwrap();
        fs::create_dir_all(path(&dir).parent().unwrap()).unwrap();
        for contents in [
            "{ quebrado".to_string(),
            "[]".to_string(),
            r#"{"displayName":42}"#.to_string(),
            r#"{"displayName":""}"#.to_string(),
            format!(r#"{{"displayName":"{}"}}"#, "N".repeat(101)),
            "{\"displayName\":\"Ana\\u0007\"}".to_string(),
        ] {
            fs::write(path(&dir), &contents).unwrap();
            assert_eq!(load(&path(&dir)).display_name(), None, "{contents}");
        }
        // Grande demais.
        let mut big = br#"{"displayName":"Ana","x":""#.to_vec();
        big.resize(MAX_SETTINGS_BYTES as usize + 10, b'a');
        big.extend_from_slice(b"\"}");
        fs::write(path(&dir), big).unwrap();
        assert_eq!(load(&path(&dir)).display_name(), None);
    }

    #[test]
    fn malformed_file_is_replaced_on_set() {
        let dir = TempDir::new().unwrap();
        fs::create_dir_all(path(&dir).parent().unwrap()).unwrap();
        fs::write(path(&dir), "{ quebrado").unwrap();
        set_display_name(&path(&dir), "Ana").unwrap();
        assert_eq!(load(&path(&dir)).display_name(), Some("Ana"));
    }

    #[test]
    fn settings_live_under_prelo_config_dir() {
        if let Some(p) = settings_path() {
            assert!(p.ends_with("Prelo/settings.json") || p.ends_with("Prelo\\settings.json"));
        }
    }
}
