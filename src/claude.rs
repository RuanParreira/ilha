//! Consumo de tokens do Claude Code, lido dos logs locais.
//!
//! O Claude Code grava cada sessão em `~/.claude/projects/<projeto>/<id>.jsonl`;
//! cada resposta do modelo traz `message.usage`. Na partida lemos os arquivos
//! recentes; depois o inotify avisa quando um arquivo cresce e lemos só o que
//! foi acrescentado. Nada sai da máquina.
//!
//! Uma mesma resposta aparece em várias linhas (uma por bloco de conteúdo,
//! com o mesmo `usage`), então deduplicamos por `message.id` + `requestId`.
//! Os logs não trazem a porcentagem do limite do plano; só tokens.

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, Local, NaiveDate};
use futures::SinkExt;
use futures::channel::mpsc::Sender;
use notify::{RecursiveMode, Watcher};
use serde::Deserialize;

/// Arquivos sem escrita há mais que isso não entram na leitura inicial.
const HISTORY: Duration = Duration::from_secs(8 * 24 * 3600);
/// Por quantos dias guardamos os totais diários.
const HISTORY_DAYS: u64 = 8;
/// Sem escrita nos logs por este tempo = Claude parado.
const ACTIVE_WINDOW: Duration = Duration::from_secs(20);
/// Junta rajadas de escrita (o Claude grava várias linhas seguidas).
const DEBOUNCE: Duration = Duration::from_millis(300);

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

    /// Fração dos tokens que veio do cache (lido), 0–1.
    pub fn cache_share(&self) -> f32 {
        match self.total() {
            0 => 0.0,
            total => self.cache_read as f32 / total as f32,
        }
    }

    fn add(&mut self, other: &Usage) {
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
    pub usage: Usage,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClaudeStats {
    /// Totais por dia (data local), só dos últimos dias.
    pub by_day: BTreeMap<NaiveDate, Usage>,
    /// Sessão com a escrita mais recente.
    pub session: Option<Session>,
    /// Algum log foi escrito há pouco: o Claude está trabalhando.
    pub active: bool,
    /// Quando algum log do Claude foi escrito por último.
    pub last_activity: Option<DateTime<Local>>,
}

impl ClaudeStats {
    pub fn day(&self, day: NaiveDate) -> Usage {
        self.by_day.get(&day).copied().unwrap_or_default()
    }

    /// Soma de `days` dias terminando em `today` (inclusive).
    pub fn last_days(&self, today: NaiveDate, days: u64) -> Usage {
        let from = today - chrono::Days::new(days.saturating_sub(1));
        let mut sum = Usage::default();
        for usage in self.by_day.range(from..=today).map(|(_, u)| u) {
            sum.add(usage);
        }
        sum
    }
}

/// Stream com as estatísticas sempre que mudam (inclusive quando o Claude
/// para de trabalhar).
pub fn watch() -> impl futures::Stream<Item = ClaudeStats> {
    cosmic::iced::stream::channel(4, |mut tx: Sender<ClaudeStats>| async move {
        let Some(root) = std::env::var_os("HOME").map(|h| Path::new(&h).join(".claude/projects"))
        else {
            return;
        };
        if !root.is_dir() {
            tracing::info!("sem logs do Claude Code");
            return;
        }

        // O watcher é criado antes da leitura inicial para não perder escritas.
        let (events_tx, mut events) = tokio::sync::mpsc::unbounded_channel::<PathBuf>();
        let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(event) = res
                && (event.kind.is_modify() || event.kind.is_create())
            {
                for path in event.paths {
                    if path.extension().is_some_and(|e| e == "jsonl") {
                        let _ = events_tx.send(path);
                    }
                }
            }
        });
        let mut watcher = match watcher {
            Ok(w) => w,
            Err(err) => {
                tracing::warn!(?err, "inotify indisponível; consumo do Claude desativado");
                return;
            }
        };
        if let Err(err) = watcher.watch(&root, RecursiveMode::Recursive) {
            tracing::warn!(?err, "não consegui observar ~/.claude/projects");
            return;
        }

        let scan_root = root.clone();
        let Ok(mut tracker) = tokio::task::spawn_blocking(move || Tracker::scan(&scan_root)).await
        else {
            return;
        };

        let mut last = None;
        loop {
            let stats = tracker.stats();
            if last.as_ref() != Some(&stats) {
                if tx.send(stats.clone()).await.is_err() {
                    return;
                }
                last = Some(stats);
            }

            // Ativo: acorda quando a janela de atividade acabar.
            let idle_at = tracker.last_write.map(|at| at + ACTIVE_WINDOW);
            let wake = async {
                match idle_at {
                    Some(at) if at > Instant::now() => {
                        tokio::time::sleep_until(at.into()).await;
                    }
                    _ => futures::future::pending::<()>().await,
                }
            };

            tokio::select! {
                Some(path) = events.recv() => {
                    tokio::time::sleep(DEBOUNCE).await;
                    let mut changed = vec![path];
                    while let Ok(p) = events.try_recv() {
                        changed.push(p);
                    }
                    changed.sort();
                    changed.dedup();
                    tracker = tokio::task::spawn_blocking(move || {
                        for path in &changed {
                            tracker.read_new(path);
                        }
                        tracker
                    })
                    .await
                    .expect("leitura dos logs não entra em pânico");
                }
                () = wake => {}
            }
        }
    })
}

#[derive(Default)]
struct FileState {
    /// Bytes já lidos.
    offset: u64,
    /// Linha incompleta no fim da última leitura.
    partial: String,
    project: Option<String>,
}

struct Message {
    day: NaiveDate,
    file: PathBuf,
    usage: Usage,
}

#[derive(Default)]
struct Tracker {
    files: HashMap<PathBuf, FileState>,
    /// `message.id` + `requestId` → resposta.
    messages: HashMap<String, Message>,
    /// Arquivo da sessão atual (o escrito por último).
    current: Option<PathBuf>,
    /// Última escrita vista ao vivo; a leitura inicial não conta.
    last_write: Option<Instant>,
    /// Hora da última escrita (ao vivo ou, na partida, data do arquivo).
    last_activity: Option<DateTime<Local>>,
}

impl Tracker {
    fn scan(root: &Path) -> Self {
        let mut tracker = Tracker::default();
        let now = SystemTime::now();
        let mut newest: Option<(SystemTime, PathBuf)> = None;
        for path in jsonl_files(root) {
            let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            let recent =
                modified.is_some_and(|t| now.duration_since(t).unwrap_or_default() < HISTORY);
            if recent {
                tracker.read_new(&path);
                if let Some(t) = modified
                    && newest.as_ref().is_none_or(|(n, _)| t > *n)
                {
                    newest = Some((t, path));
                }
            } else {
                // Antigo: só marca o fim, para ler o que vier depois.
                let len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                tracker.files.insert(
                    path,
                    FileState {
                        offset: len,
                        ..Default::default()
                    },
                );
            }
        }
        // A leitura inicial não conta como atividade.
        tracker.last_write = None;
        tracker.last_activity = newest.as_ref().map(|(t, _)| DateTime::<Local>::from(*t));
        tracker.current = newest.map(|(_, path)| path);
        tracker
    }

    fn read_new(&mut self, path: &Path) {
        let Ok(mut file) = File::open(path) else {
            return;
        };
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        let state = self.files.entry(path.to_owned()).or_default();
        if len < state.offset {
            // Arquivo truncado/reescrito: recomeça.
            *state = FileState::default();
        }
        if len == state.offset {
            return;
        }
        let mut buf = String::new();
        if file.seek(SeekFrom::Start(state.offset)).is_err()
            || file.read_to_string(&mut buf).is_err()
        {
            return;
        }
        state.offset = len;

        let text = std::mem::take(&mut state.partial) + &buf;
        let (complete, rest) = match text.rfind('\n') {
            Some(i) => text.split_at(i + 1),
            None => ("", text.as_str()),
        };
        state.partial = rest.to_owned();

        let oldest = Local::now().date_naive() - chrono::Days::new(HISTORY_DAYS);
        for line in complete.lines() {
            // Filtro barato antes do JSON: só interessam respostas e o cwd.
            let has_usage = line.contains("\"usage\"");
            if !has_usage && (state.project.is_some() || !line.contains("\"cwd\"")) {
                continue;
            }
            let Ok(entry) = serde_json::from_str::<Line>(line) else {
                continue;
            };
            if let Some(cwd) = &entry.cwd {
                state.project = Path::new(cwd)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned());
            }
            let (Some(msg), Some(ts)) = (entry.message, entry.timestamp) else {
                continue;
            };
            let (Some(id), Some(raw)) = (msg.id, msg.usage) else {
                continue;
            };
            let Ok(ts) = DateTime::parse_from_rfc3339(&ts) else {
                continue;
            };
            let day = ts.with_timezone(&Local).date_naive();
            if day < oldest {
                continue;
            }
            let key = format!("{id}:{}", entry.request_id.unwrap_or_default());
            self.messages.insert(
                key,
                Message {
                    day,
                    file: path.to_owned(),
                    usage: Usage {
                        input: raw.input_tokens,
                        output: raw.output_tokens,
                        cache_write: raw.cache_creation_input_tokens,
                        cache_read: raw.cache_read_input_tokens,
                    },
                },
            );
        }
        self.current = Some(path.to_owned());
        self.last_write = Some(Instant::now());
        self.last_activity = Some(Local::now());
    }

    fn stats(&self) -> ClaudeStats {
        let mut by_day: BTreeMap<NaiveDate, Usage> = BTreeMap::new();
        for msg in self.messages.values() {
            by_day.entry(msg.day).or_default().add(&msg.usage);
        }

        let session = self.current.as_ref().map(|path| {
            let mut usage = Usage::default();
            for msg in self.messages.values().filter(|m| &m.file == path) {
                usage.add(&msg.usage);
            }
            Session {
                project: self
                    .files
                    .get(path)
                    .and_then(|f| f.project.clone())
                    .unwrap_or_else(|| "?".to_owned()),
                usage,
            }
        });

        ClaudeStats {
            by_day,
            session,
            active: self
                .last_write
                .is_some_and(|at| at.elapsed() < ACTIVE_WINDOW),
            last_activity: self.last_activity,
        }
    }
}

fn jsonl_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_owned()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "jsonl") {
                out.push(path);
            }
        }
    }
    out
}

#[derive(Deserialize)]
struct Line {
    timestamp: Option<String>,
    #[serde(rename = "requestId")]
    request_id: Option<String>,
    cwd: Option<String>,
    message: Option<LineMessage>,
}

#[derive(Deserialize)]
struct LineMessage {
    id: Option<String>,
    usage: Option<RawUsage>,
}

#[derive(Deserialize)]
struct RawUsage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    cache_creation_input_tokens: u64,
    #[serde(default)]
    cache_read_input_tokens: u64,
}

/// "834", "12,3 mil", "1,2 mi", "3,4 bi".
pub fn fmt_tokens(n: u64) -> String {
    let (value, unit) = match n {
        0..1_000 => return n.to_string(),
        1_000..1_000_000 => (n as f64 / 1e3, "mil"),
        1_000_000..1_000_000_000 => (n as f64 / 1e6, "mi"),
        _ => (n as f64 / 1e9, "bi"),
    };
    let text = if value < 100.0 {
        format!("{value:.1}")
    } else {
        format!("{value:.0}")
    };
    format!("{} {unit}", text.replace('.', ",").trim_end_matches(",0"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_tokens_in_portuguese() {
        assert_eq!(fmt_tokens(834), "834");
        assert_eq!(fmt_tokens(12_345), "12,3 mil");
        assert_eq!(fmt_tokens(5_000), "5 mil");
        assert_eq!(fmt_tokens(250_400), "250 mil");
        assert_eq!(fmt_tokens(1_234_567), "1,2 mi");
        assert_eq!(fmt_tokens(3_400_000_000), "3,4 bi");
    }

    #[test]
    fn reads_appended_lines_and_dedupes_repeated_messages() {
        let dir = std::env::temp_dir().join(format!("ilha-claude-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let now = chrono::Utc::now().to_rfc3339();
        let line = |id: &str, out: u64| {
            format!(
                r#"{{"type":"assistant","timestamp":"{now}","requestId":"r-{id}","cwd":"/home/x/meu-projeto","message":{{"id":"{id}","usage":{{"input_tokens":10,"output_tokens":{out},"cache_creation_input_tokens":100,"cache_read_input_tokens":1000}}}}}}"#
            ) + "\n"
        };

        // Mesma resposta duas vezes + uma linha ainda incompleta.
        let first = line("a", 5) + &line("a", 5);
        let second = line("b", 7);
        let (head, tail) = second.split_at(20);
        std::fs::write(&path, first.clone() + head).unwrap();

        let mut tracker = Tracker::default();
        tracker.read_new(&path);
        let today = Local::now().date_naive();
        assert_eq!(tracker.stats().day(today).output, 5);

        std::fs::write(&path, first + head + tail).unwrap();
        tracker.read_new(&path);
        let stats = tracker.stats();
        assert_eq!(stats.day(today).output, 12);
        assert_eq!(stats.day(today).total(), 2 * (10 + 100 + 1000) + 12);
        assert_eq!(stats.session.unwrap().project, "meu-projeto");
        assert!(stats.active);

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
