//! Preferências da ilha, em `%LOCALAPPDATA%\Ilha\config.json`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::ds::Accent;

/// Quando a ilha fechada vira só a linha no topo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Hide {
    Never,
    /// Com uma janela ocupando o topo, embaixo dela.
    #[default]
    Covered,
    Always,
}

impl Hide {
    /// A ilha fica recolhida, com (`covered`) ou sem uma janela sob ela.
    pub fn tucks(self, covered: bool) -> bool {
        match self {
            Self::Never => false,
            Self::Covered => covered,
            Self::Always => true,
        }
    }
}

/// Campo ausente vale o padrão: um arquivo de versão anterior continua lido.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub hide: Hide,
    /// Identificador do monitor escolhido; `None` segue o principal.
    pub monitor: Option<String>,
    /// Lê os logs do Claude Code e do Codex e mostra a aba Agents.
    pub agents: bool,
    pub accent: Accent,
    /// Contorno fino, para a ilha não sumir sobre fundo escuro.
    pub border: bool,
    /// Solta do topo da tela, em vez de presa a ele.
    pub floating: bool,
    /// Fundo de vidro em vez de preto; só na flutuante.
    pub glass: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            hide: Hide::default(),
            monitor: None,
            agents: true,
            accent: Accent::default(),
            border: false,
            floating: false,
            glass: false,
        }
    }
}

pub fn path() -> Option<PathBuf> {
    crate::store::data_path("config.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_keep_their_defaults() {
        let config: Config = serde_json::from_str(r#"{"hide":"always"}"#).unwrap();
        assert_eq!(config.hide, Hide::Always);
        assert!(config.agents && config.monitor.is_none());
        let all = Config {
            hide: Hide::Never,
            monitor: Some("tela".into()),
            agents: false,
            accent: Accent::Pink,
            border: true,
            floating: true,
            glass: true,
        };
        let text = serde_json::to_string(&all).unwrap();
        assert_eq!(serde_json::from_str::<Config>(&text).unwrap(), all);
    }

    #[test]
    fn hiding_follows_the_choice() {
        for (hide, free, covered) in [
            (Hide::Never, false, false),
            (Hide::Covered, false, true),
            (Hide::Always, true, true),
        ] {
            assert_eq!((hide.tucks(false), hide.tucks(true)), (free, covered));
        }
    }
}
