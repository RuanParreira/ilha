//! Estado compartilhado dos agentes; cada adaptador normaliza seus próprios eventos.

use chrono::{DateTime, Local, NaiveDate};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::SystemTime;

/// No Windows, dados da ilha para um agente (marcas dos hooks, eventos):
/// `%LOCALAPPDATA%\Ilha\<agente>`, junto da agenda, em vez de criar `~/.cache`
/// no perfil. No Linux cada adaptador mantém o caminho XDG dele.
#[cfg(windows)]
pub fn windows_dir(agent: &str) -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Ilha").join(agent))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Provider {
    #[default]
    Claude,
    Codex,
}

impl Provider {
    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Codex => "Codex",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub cache_write: u64,
    pub cache_read: u64,
}

impl Usage {
    pub fn total(&self) -> u64 {
        self.input + self.output + self.cache_write + self.cache_read
    }

    pub fn add(&mut self, other: &Usage) {
        self.input += other.input;
        self.output += other.output;
        self.cache_write += other.cache_write;
        self.cache_read += other.cache_read;
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    /// Última pasta do diretório onde o Claude Code roda.
    pub project: String,
    /// Título que o Claude Code deu à sessão (também vai no título do
    /// terminal).
    pub title: Option<String>,
    pub usage: Usage,
}

/// Uma sessão do Claude Code com algo acontecendo agora (um slime na ilha).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LiveSession {
    pub provider: Provider,
    /// Sessão iniciada pelo aplicativo desktop, em vez de um terminal.
    pub desktop: bool,
    /// Id da sessão (nome do log, o mesmo `session_id` dos hooks).
    pub id: String,
    pub project: String,
    pub title: Option<String>,
    pub active: bool,
    /// Início do turno em andamento.
    pub since: Option<SystemTime>,
    /// Tokens de saída do turno em andamento (subagentes inclusos).
    pub turn_output: u64,
    pub doing: Doing,
    pub waiting: bool,
    pub compacting: bool,
    pub celebrating: bool,
    pub oops: bool,
    pub startled: bool,
    /// Encerrou há pouco (`LEAVING`, ou `CLEARING` no `/clear`): se despede.
    pub ended: Option<SystemTime>,
    /// Encerrou por `/clear` (o terminal continua): é limpo, não some.
    pub cleared: bool,
    /// Primeira sessão da cadeia de `/clear` de onde esta veio (o mesmo
    /// terminal): mesmo pet, mesma cor.
    pub follows: Option<String>,
}

/// O que o Claude está fazendo, pela última linha escrita nos logs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Doing {
    /// Prompt ou resultado de ferramenta recebido, ou pensando/escrevendo:
    /// a vez é do modelo.
    #[default]
    Thinking,
    /// Pediu uma ferramenta e ela roda.
    Tool(Tool),
}

/// Família da ferramenta em uso (cada uma tem uma animação).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// Comandos e o resto.
    Build,
    /// Edit, Write, NotebookEdit.
    Write,
    /// Read, Grep, Glob, LSP.
    Search,
    /// WebSearch, WebFetch e ferramentas MCP.
    Web,
    /// Subagentes (Agent/Task).
    Team,
}

impl Tool {
    pub fn from_name(name: &str) -> Self {
        match name {
            "Edit" | "Write" | "MultiEdit" | "NotebookEdit" | "apply_patch" => Tool::Write,
            "Read" | "Grep" | "Glob" | "LSP" => Tool::Search,
            "WebSearch" | "WebFetch" | "webrun" | "web.run" | "web__run" => Tool::Web,
            "Agent" | "Task" | "spawn_agent" | "send_message" | "wait_agent" | "followup_task" => {
                Tool::Team
            }
            _ if name.starts_with("mcp__") => Tool::Web,
            _ => Tool::Build,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentStats {
    pub provider: Provider,
    /// Totais por dia (data local), só dos últimos dias.
    pub by_day: BTreeMap<NaiveDate, Usage>,
    /// Sessão com a escrita mais recente.
    pub session: Option<Session>,
    /// Algum log foi escrito há pouco: o Claude está trabalhando.
    pub active: bool,
    /// O que ele faz enquanto `active`.
    pub doing: Doing,
    /// Algum pedido de aprovação aberto (marcado pelos hooks).
    pub waiting: bool,
    /// Alguma sessão compactando o contexto (marcado pelos hooks).
    pub compacting: bool,
    /// Um turno acabou de terminar.
    pub celebrating: bool,
    /// Uma ferramenta acabou de falhar (`"is_error":true` no resultado).
    pub oops: bool,
    /// Você acabou de interromper o turno.
    pub startled: bool,
    /// Quando algum log do Claude foi escrito por último.
    pub last_activity: Option<DateTime<Local>>,
    /// Sessões com algo acontecendo, em ordem estável (projeto, id).
    pub sessions: Vec<LiveSession>,
    /// Alguma sessão encerrou há pouco (`LEAVING`/`CLEARING`): quando.
    pub leaving: Option<SystemTime>,
    /// A última a encerrar foi por `/clear`.
    pub cleared: bool,
}

impl AgentStats {
    pub fn day(&self, day: NaiveDate) -> Usage {
        self.by_day.get(&day).copied().unwrap_or_default()
    }
}

/// A ilha fechada reúne sessões; a aba mantém consumo e limites separados.
pub fn combine(claude: Option<&AgentStats>, codex: Option<&AgentStats>) -> Option<AgentStats> {
    let states: Vec<_> = [claude, codex].into_iter().flatten().collect();
    let primary = states.iter().max_by_key(|s| {
        (
            s.waiting,
            s.compacting,
            s.active,
            s.leaving.is_some(),
            s.celebrating,
            s.last_activity,
        )
    })?;
    let mut out = (*primary).clone();
    out.by_day.clear();
    out.sessions.clear();
    for state in &states {
        for (day, usage) in &state.by_day {
            out.by_day.entry(*day).or_default().add(usage);
        }
        out.sessions.extend(state.sessions.iter().cloned());
    }
    out.active = states.iter().any(|s| s.active);
    out.waiting = states.iter().any(|s| s.waiting);
    out.compacting = states.iter().any(|s| s.compacting);
    out.celebrating = states.iter().any(|s| s.celebrating);
    out.oops = states.iter().any(|s| s.oops);
    out.startled = states.iter().any(|s| s.startled);
    out.sessions.sort_by_key(|s| {
        (
            !s.waiting,
            !s.compacting,
            !s.active,
            s.project.clone(),
            s.id.clone(),
        )
    });
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combine_preserves_providers_and_prioritizes_approval() {
        let claude = AgentStats {
            active: true,
            sessions: vec![LiveSession {
                active: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        let codex = AgentStats {
            provider: Provider::Codex,
            waiting: true,
            sessions: vec![LiveSession {
                provider: Provider::Codex,
                waiting: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        let result = combine(Some(&claude), Some(&codex)).unwrap();
        assert_eq!(result.provider, Provider::Codex);
        assert!(result.active && result.waiting);
        assert_eq!(result.sessions.len(), 2);
        assert_eq!(result.sessions[0].provider, Provider::Codex);
        assert!(combine(None, None).is_none());
    }
    #[test]
    fn codex_browser_aliases_use_the_web_pose() {
        for name in ["webrun", "web.run", "web__run", "WebFetch", "WebSearch"] {
            assert_eq!(Tool::from_name(name), Tool::Web, "{name}");
        }
        assert_eq!(Tool::from_name("unknown-command"), Tool::Build);
    }
}
