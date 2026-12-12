//! Codex local: histórico incremental dos rollouts e eventos mínimos dos hooks.
//! O formato dos rollouts é interno; campos desconhecidos são ignorados.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use chrono::{DateTime, Local, TimeDelta};
use futures::{SinkExt, channel::mpsc::Sender};
use notify::{RecursiveMode, Watcher};
use serde_json::Value;

use crate::agents::{AgentStats, Doing, LiveSession, Provider, Session, Tool, Usage};
use crate::claude::{Limits, Window};

const HISTORY: Duration = Duration::from_secs(8 * 86400);
const TURN_CAP: Duration = Duration::from_secs(30 * 60);
const WAIT_CAP: Duration = Duration::from_secs(30 * 60);
const COMPACT_CAP: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Update {
    pub stats: AgentStats,
    pub limits: Option<Limits>,
}

pub fn home() -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|p| p.join(".codex")))
}

pub fn watch() -> impl futures::Stream<Item = Update> {
    cosmic::iced::stream::channel(4, |mut tx: Sender<Update>| async move {
        let Some(home) = home() else { return };
        let cache = crate::agents::windows_dir("codex");
        let Some(cache) = cache else { return };
        if let Err(error) = std::fs::create_dir_all(&cache) {
            tracing::warn!(?error, "não consegui criar a pasta dos eventos do Codex");
        }
        let logs = home.join("sessions");
        let (events_tx, mut events) = tokio::sync::mpsc::unbounded_channel();
        let watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| match event {
                Ok(event)
                    if event.kind.is_create()
                        || event.kind.is_modify()
                        || event.kind.is_remove() =>
                {
                    for path in event.paths {
                        if path.extension().is_some_and(|x| x == "jsonl") || path.is_dir() {
                            let _ = events_tx.send(path);
                        }
                    }
                }
                Err(error) => tracing::warn!(?error, "falha ao observar os logs do Codex"),
                _ => {}
            });
        let Ok(mut watcher) = watcher else { return };
        // Observa o pai também: instalar Codex depois de abrir a ilha funciona.
        if home.is_dir() {
            let _ = watcher.watch(&home, RecursiveMode::NonRecursive);
        } else if let Some(parent) = home.parent() {
            let _ = watcher.watch(parent, RecursiveMode::NonRecursive);
        }
        let mut watching_home = home.is_dir();
        let mut watching_logs =
            logs.is_dir() && watcher.watch(&logs, RecursiveMode::Recursive).is_ok();
        let _ = watcher.watch(&cache, RecursiveMode::NonRecursive);
        let scan_logs = logs.clone();
        let scan_cache = cache.clone();
        let Ok(mut tracker) = tokio::task::spawn_blocking(move || {
            let mut tracker = Tracker::default();
            for path in recent_files(&scan_logs)
                .into_iter()
                .chain(recent_files(&scan_cache))
            {
                tracker.read_new(&path);
            }
            tracker
        })
        .await
        else {
            return;
        };
        let mut last = None;
        loop {
            let update = tracker.snapshot(SystemTime::now());
            // Sem histórico, não habilita uma aba vazia nem consulta a conta.
            if (!tracker.sessions.is_empty() || last.is_some()) && last.as_ref() != Some(&update) {
                if tx.send(update.clone()).await.is_err() {
                    return;
                }
                last = Some(update);
            }
            let deadline = tracker.next_deadline(SystemTime::now());
            let wake = async {
                if let Some(duration) = deadline {
                    tokio::time::sleep(duration).await;
                } else {
                    futures::future::pending::<()>().await;
                }
            };
            tokio::select! {
                Some(path) = events.recv() => {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    let mut paths = vec![path];
                    while let Ok(path) = events.try_recv() { paths.push(path); }
                    if !watching_home && home.is_dir() {
                        watching_home = watcher.watch(&home, RecursiveMode::NonRecursive).is_ok();
                    }
                    paths.retain(|path| path.starts_with(&logs) || path.starts_with(&cache));
                    if !watching_logs && logs.is_dir() {
                        watching_logs = watcher.watch(&logs, RecursiveMode::Recursive).is_ok();
                        paths.push(logs.clone());
                    }
                    paths.sort(); paths.dedup();
                    tracker = tokio::task::spawn_blocking(move || {
                        for path in paths {
                            if path.is_dir() {
                                for file in recent_files(&path) { tracker.read_new(&file); }
                            } else { tracker.read_new(&path); }
                        }
                        tracker
                    }).await.expect("leitura do Codex não entra em pânico");
                }
                () = wake => {}
            }
        }
    })
}

fn recent_files(root: &Path) -> Vec<PathBuf> {
    let mut stack = vec![root.to_owned()];
    let mut files = Vec::new();
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            // Não segue links para fora do diretório de sessões.
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                stack.push(path);
            } else if kind.is_file()
                && path.extension().is_some_and(|x| x == "jsonl")
                && entry
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .is_some_and(|at| at.elapsed().unwrap_or_default() < HISTORY)
            {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

#[derive(Default)]
struct FileState {
    offset: u64,
    partial: Vec<u8>,
    session: Option<String>,
    modern_usage: bool,
}

#[derive(Default)]
struct State {
    project: String,
    desktop: bool,
    parent: Option<String>,
    subagent: bool,
    turn: Option<String>,
    since: Option<SystemTime>,
    at: Option<SystemTime>,
    active: bool,
    doing: Doing,
    waiting: Option<SystemTime>,
    approval_at: Option<SystemTime>,
    auto_review: bool,
    review_at: Option<SystemTime>,
    compacting: Option<SystemTime>,
    finished: Option<SystemTime>,
    interrupted: Option<SystemTime>,
    failed: Option<SystemTime>,
    ended: Option<SystemTime>,
    cumulative: Usage,
    modern_usage: bool,
}

struct Record {
    at: DateTime<Local>,
    session: String,
    turn: String,
    usage: Usage,
}

#[derive(Default)]
struct Tracker {
    files: HashMap<PathBuf, FileState>,
    sessions: HashMap<String, State>,
    records: HashMap<(String, String), Record>,
    limits: Option<(SystemTime, Limits)>,
}

fn time(value: &Value) -> Option<SystemTime> {
    DateTime::parse_from_rfc3339(value.as_str()?)
        .ok()
        .map(Into::into)
}

fn usage(raw: &Value) -> Usage {
    let get = |name| raw[name].as_u64().unwrap_or(0);
    let cache_read = get("cached_input_tokens");
    let cache_write = get("cache_write_input_tokens");
    // No Codex, cache já está na entrada e raciocínio já está na saída.
    Usage {
        input: get("input_tokens")
            .saturating_sub(cache_read)
            .saturating_sub(cache_write),
        output: get("output_tokens"),
        cache_read,
        cache_write,
    }
}

fn parse_limits(raw: &Value) -> Option<Limits> {
    let window = |name: &str| -> Option<Window> {
        let raw = &raw[name];
        let percent = raw["used_percent"].as_f64()?;
        let minutes = raw["window_minutes"].as_i64()?;
        if !percent.is_finite() || minutes <= 0 {
            return None;
        }
        Some(Window {
            percent: percent.floor().clamp(0.0, 100.0) as u8,
            span: TimeDelta::try_minutes(minutes)?,
            resets: raw["resets_at"]
                .as_i64()
                .and_then(|t| DateTime::from_timestamp(t, 0))
                .map(|t| t.with_timezone(&Local)),
        })
    };
    let limits = Limits {
        session: window("primary"),
        week: window("secondary"),
    };
    (limits.session.is_some() || limits.week.is_some()).then_some(limits)
}

/// Tipos de linha que interessam, entre aspas (o `task_complete` não casa
/// dentro de `task_completed`). Prontos aqui: montados por linha, eram 13
/// alocações em cada uma de dezenas de MB de log.
const KINDS: [&str; 13] = [
    "\"session_meta\"",
    "\"turn_context\"",
    "\"token_usage_record\"",
    "\"ilha_hook\"",
    "\"task_started\"",
    "\"task_complete\"",
    "\"task_completed\"",
    "\"turn_aborted\"",
    "\"token_count\"",
    "\"function_call\"",
    "\"custom_tool_call\"",
    "\"function_call_output\"",
    "\"custom_tool_call_output\"",
];

impl Tracker {
    fn read_new(&mut self, path: &Path) {
        let mut file = match File::open(path) {
            Ok(file) => file,
            // Log apagado: esquece o arquivo, como no Claude.
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                self.files.remove(path);
                return;
            }
            Err(_) => return,
        };
        let Ok(metadata) = file.metadata() else {
            return;
        };
        let mut state = self.files.remove(path).unwrap_or_default();
        if metadata.len() < state.offset {
            state = FileState::default();
        }
        if file.seek(SeekFrom::Start(state.offset)).is_err() {
            self.files.insert(path.to_owned(), state);
            return;
        }
        let mut bytes = Vec::new();
        if file.read_to_end(&mut bytes).is_err() {
            self.files.insert(path.to_owned(), state);
            return;
        }
        state.offset += bytes.len() as u64;
        // Sem resto anterior (o caso comum), usa a leitura sem copiar.
        if state.partial.is_empty() {
            state.partial = bytes;
        } else {
            state.partial.extend(bytes);
        }
        if let Some(end) = state.partial.iter().rposition(|b| *b == b'\n') {
            // O resto fica num buffer novo e pequeno: com `drain`, o `partial`
            // guardava para sempre a capacidade do log inteiro (dezenas de MB).
            let rest = state.partial.split_off(end + 1);
            let complete = std::mem::replace(&mut state.partial, rest);
            state.modern_usage |= complete
                .windows(b"\"token_usage_record\"".len())
                .any(|w| w == b"\"token_usage_record\"");
            for line in complete
                .split(|b| *b == b'\n')
                .filter(|line| !line.is_empty())
            {
                // Descarta mensagens e saídas antes do JSON: só metadados interessam.
                let Ok(text) = std::str::from_utf8(line) else {
                    continue;
                };
                if !KINDS.iter().any(|kind| text.contains(kind)) {
                    continue;
                }
                if let Ok(value) = serde_json::from_slice::<Value>(line) {
                    self.consume(value, &mut state);
                }
            }
        }
        self.files.insert(path.to_owned(), state);
        let oldest = Local::now().date_naive() - chrono::Days::new(8);
        self.records
            .retain(|_, record| record.at.date_naive() >= oldest);
    }

    fn consume(&mut self, value: Value, file: &mut FileState) {
        let kind = value["type"].as_str().unwrap_or_default();
        let raw = &value["payload"];
        let Some(at) = time(&value["timestamp"]) else {
            return;
        };
        if kind == "session_meta" {
            let Some(id) = raw["id"].as_str() else { return };
            file.session = Some(id.to_owned());
            let state = self.sessions.entry(id.to_owned()).or_default();
            state.project = project(&raw["cwd"]);
            state.desktop = raw["originator"]
                .as_str()
                .is_some_and(|s| s.to_lowercase().contains("desktop"));
            state.subagent = raw.pointer("/source/subagent").is_some();
            state.parent = raw
                .pointer("/source/subagent/thread_spawn/parent_thread_id")
                .and_then(Value::as_str)
                .map(str::to_owned);
            return;
        }
        let id = if kind == "ilha_hook" {
            raw["session_id"].as_str().map(str::to_owned)
        } else {
            file.session.clone()
        };
        let Some(id) = id else { return };
        let state = self.sessions.entry(id.clone()).or_default();
        if kind == "turn_context" {
            if state.review_at.is_none_or(|previous| at >= previous) {
                state.auto_review = raw["approvals_reviewer"] == "auto_review";
                state.review_at = Some(at);
                if state.auto_review {
                    state.waiting = None;
                }
            }
            return;
        }
        // Hooks e rollouts chegam separadamente: a resolução pode preceder
        // um evento de atividade já lido, sem ser anterior ao pedido aberto.
        if kind == "ilha_hook" {
            let event = raw["event"].as_str().unwrap_or_default();
            let same_turn = raw["turn_id"]
                .as_str()
                .zip(state.turn.as_deref())
                .is_none_or(|(event_turn, active_turn)| event_turn == active_turn);
            // Um hook de término pode executar depois de o próximo turno começar.
            if !same_turn && !matches!(event, "UserPromptSubmit" | "SessionStart") {
                return;
            }
            if same_turn && state.approval_at.is_none_or(|previous| at >= previous) {
                match event {
                    "PermissionRequest" => {
                        state.waiting = (!state.auto_review).then_some(at);
                        state.approval_at = Some(at);
                    }
                    "PostToolUse" | "Stop" | "Interrupt" | "SessionEnd" | "UserPromptSubmit" => {
                        state.waiting = None;
                        state.approval_at = Some(at);
                    }
                    _ => {}
                }
            }
        }
        if kind == "token_usage_record" {
            if let (Some(response), Some(raw_usage)) =
                (raw["response_id"].as_str(), raw.get("usage"))
            {
                if !state.modern_usage {
                    self.records.retain(|(session, response), _| {
                        session != &id || !response.starts_with("legacy:")
                    });
                    state.modern_usage = true;
                }
                let owner = raw["thread_id"].as_str().unwrap_or(&id).to_owned();
                self.records.insert(
                    (owner.clone(), response.to_owned()),
                    Record {
                        at: at.into(),
                        session: owner,
                        turn: raw["turn_id"].as_str().unwrap_or_default().to_owned(),
                        usage: usage(raw_usage),
                    },
                );
            }
            return;
        }
        if kind == "event_msg" && raw["type"] == "token_count" {
            if let Some(limits) = parse_limits(&raw["rate_limits"])
                && self.limits.as_ref().is_none_or(|(old, _)| at >= *old)
            {
                self.limits = Some((at, limits));
            }
            if !file.modern_usage
                && !state.modern_usage
                && let Some(total) = raw.pointer("/info/total_token_usage")
            {
                let total = usage(total);
                let previous = state.cumulative;
                if total.total() <= previous.total() {
                    return;
                }
                let delta = Usage {
                    input: total.input.saturating_sub(previous.input),
                    output: total.output.saturating_sub(previous.output),
                    cache_read: total.cache_read.saturating_sub(previous.cache_read),
                    cache_write: total.cache_write.saturating_sub(previous.cache_write),
                };
                state.cumulative = total;
                self.records.insert(
                    (id.clone(), format!("legacy:{}", total.total())),
                    Record {
                        at: at.into(),
                        session: id.clone(),
                        turn: state.turn.clone().unwrap_or_default(),
                        usage: delta,
                    },
                );
            }
            return;
        }
        // Histórico e hooks chegam por arquivos diferentes: eventos antigos não desfazem novos.
        if state.at.is_some_and(|old| at < old) {
            return;
        }
        let event = if kind == "ilha_hook" {
            raw["event"].as_str()
        } else {
            raw["type"].as_str()
        }
        .unwrap_or_default();
        let relevant = kind == "ilha_hook"
            || (kind == "event_msg"
                && matches!(
                    event,
                    "task_started" | "task_complete" | "task_completed" | "turn_aborted"
                ))
            || (kind == "response_item"
                && matches!(
                    event,
                    "function_call"
                        | "custom_tool_call"
                        | "function_call_output"
                        | "custom_tool_call_output"
                        | "reasoning"
                        | "message"
                ))
            || kind == "compacted";
        if !relevant {
            return;
        }
        if kind == "ilha_hook" && state.project.is_empty() {
            state.project = project(&raw["cwd"]);
        }
        state.at = Some(at);
        match event {
            "task_started" | "UserPromptSubmit" => {
                let turn = raw["turn_id"].as_str().map(str::to_owned);
                if !state.active || state.turn != turn {
                    state.since = Some(at);
                }
                state.turn = turn;
                state.active = true;
                state.doing = Doing::Thinking;
                state.waiting = None;
                state.compacting = None;
                state.ended = None;
                state.finished = None;
                state.interrupted = None;
                state.failed = None;
            }
            "task_complete" | "task_completed" | "Stop" => {
                state.active = false;
                state.finished = Some(at);
                state.waiting = None;
                state.compacting = None;
            }
            "turn_aborted" | "Interrupt" => {
                state.active = false;
                state.interrupted = Some(at);
                state.finished = None;
                state.waiting = None;
                state.compacting = None;
                state.failed = None;
            }
            "SessionEnd" => {
                state.active = false;
                state.ended = Some(at);
                state.waiting = None;
                state.compacting = None;
            }
            "SessionStart" => {
                state.ended = None;
            }
            "PreCompact" => {
                state.compacting = Some(at);
            }
            "PostCompact" => {
                state.compacting = None;
            }
            "PreToolUse" => {
                state.doing = Doing::Tool(Tool::from_name(
                    raw["tool_name"].as_str().unwrap_or_default(),
                ));
            }
            "PostToolUse" => {
                state.doing = Doing::Thinking;
                if raw["failed"].as_bool() == Some(true) {
                    state.failed = Some(at);
                }
            }
            "function_call" | "custom_tool_call" => {
                // Code mode encapsula chamadas; hooks informam a ferramenta interna.
                let name = raw["name"].as_str().unwrap_or_default();
                if name != "exec" {
                    state.doing = Doing::Tool(Tool::from_name(name));
                }
            }
            "function_call_output" | "custom_tool_call_output" => {
                state.doing = Doing::Thinking;
            }
            "reasoning" | "message" if state.waiting.is_none() => {
                state.doing = Doing::Thinking;
            }
            _ => {}
        }
    }

    fn snapshot(&self, now: SystemTime) -> Update {
        let recent = |at: Option<SystemTime>, duration| {
            at.is_some_and(|at| now.duration_since(at).unwrap_or_default() < duration)
        };
        let mut stats = AgentStats {
            provider: Provider::Codex,
            ..Default::default()
        };
        for record in self.records.values() {
            stats
                .by_day
                .entry(record.at.date_naive())
                .or_default()
                .add(&record.usage);
        }
        let latest = self
            .sessions
            .iter()
            .filter(|(_, s)| !s.subagent)
            .max_by_key(|(_, s)| s.at);
        if let Some((id, state)) = latest {
            let mut usage = Usage::default();
            for record in self.records.values().filter(|r| &r.session == id) {
                usage.add(&record.usage);
            }
            stats.session = Some(Session {
                project: state.project.clone(),
                title: None,
                usage,
            });
            stats.last_activity = state.at.map(Into::into);
        }
        for (id, state) in self.sessions.iter().filter(|(_, s)| !s.subagent) {
            let active = state.active && recent(state.at, TURN_CAP);
            let waiting = recent(state.waiting, WAIT_CAP);
            let compacting = recent(state.compacting, COMPACT_CAP);
            let session = LiveSession {
                provider: Provider::Codex,
                desktop: state.desktop,
                id: id.clone(),
                project: state.project.clone(),
                title: None,
                active,
                // Esperando aprovação (sempre no meio de um turno), o turno
                // segue contando. Compactar pode ser fora de um, com `since`
                // do turno anterior: não conta.
                since: (active || waiting).then_some(state.since).flatten(),
                turn_output: self
                    .records
                    .values()
                    .filter(|r| {
                        (r.session == *id
                            || self
                                .sessions
                                .get(&r.session)
                                .is_some_and(|s| s.parent.as_ref() == Some(id)))
                            && (state.turn.as_ref().is_some_and(|t| &r.turn == t)
                                || state.since.is_some_and(|at| SystemTime::from(r.at) >= at))
                    })
                    .map(|r| r.usage.output)
                    .sum(),
                doing: state.doing,
                waiting,
                compacting,
                celebrating: !active && recent(state.finished, Duration::from_secs(4)),
                oops: recent(state.failed, Duration::from_secs(3)),
                startled: !active && recent(state.interrupted, Duration::from_secs(3)),
                ended: state
                    .ended
                    .filter(|at| recent(Some(*at), crate::claude::LEAVING)),
                cleared: false,
                follows: None,
            };
            if session.active
                || session.waiting
                || session.compacting
                || session.celebrating
                || session.oops
                || session.startled
                || session.ended.is_some()
            {
                stats.sessions.push(session);
            }
        }
        stats
            .sessions
            .sort_by_key(|s| (!s.waiting, !s.active, s.project.clone(), s.id.clone()));
        stats.active = stats.sessions.iter().any(|s| s.active);
        stats.waiting = stats.sessions.iter().any(|s| s.waiting);
        stats.compacting = stats.sessions.iter().any(|s| s.compacting);
        stats.celebrating = stats.sessions.iter().any(|s| s.celebrating);
        stats.oops = stats.sessions.iter().any(|s| s.oops);
        stats.startled = stats.sessions.iter().any(|s| s.startled);
        stats.leaving = stats.sessions.iter().filter_map(|s| s.ended).max();
        stats.doing = stats
            .sessions
            .iter()
            .find(|s| s.active)
            .map(|s| s.doing)
            .unwrap_or_default();
        let limits = self.limits.as_ref().and_then(|(_, limits)| {
            let valid = |window: &Option<Window>| {
                window
                    .as_ref()
                    .filter(|w| w.resets.is_some_and(|reset| SystemTime::from(reset) > now))
                    .cloned()
            };
            let limits = Limits {
                session: valid(&limits.session),
                week: valid(&limits.week),
            };
            (limits.session.is_some() || limits.week.is_some()).then_some(limits)
        });
        Update { stats, limits }
    }

    fn next_deadline(&self, now: SystemTime) -> Option<Duration> {
        let activity = self
            .sessions
            .values()
            .flat_map(|s| {
                [
                    (s.active.then_some(s.at).flatten(), TURN_CAP),
                    (s.waiting, WAIT_CAP),
                    (s.compacting, COMPACT_CAP),
                    (s.finished, Duration::from_secs(4)),
                    (s.failed, Duration::from_secs(3)),
                    (s.interrupted, Duration::from_secs(3)),
                    (s.ended, crate::claude::LEAVING),
                ]
            })
            .filter_map(|(at, duration)| at?.checked_add(duration)?.duration_since(now).ok())
            .filter(|d| !d.is_zero())
            .min();
        let reset = self
            .limits
            .as_ref()
            .into_iter()
            .flat_map(|(_, l)| [&l.session, &l.week])
            .flatten()
            .filter_map(|w| SystemTime::from(w.resets?).duration_since(now).ok())
            .filter(|d| !d.is_zero())
            .min();
        activity.into_iter().chain(reset).min()
    }
}

fn project(cwd: &Value) -> String {
    cwd.as_str()
        .and_then(|s| Path::new(s).file_name())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Codex".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn deleted_log_is_forgotten() {
        let dir = std::env::temp_dir().join(format!("ilha-codex-forget-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        std::fs::write(&path, "{}\n").unwrap();
        let mut tracker = Tracker::default();
        tracker.read_new(&path);
        assert!(tracker.files.contains_key(&path));
        std::fs::remove_file(&path).unwrap();
        tracker.read_new(&path);
        assert!(!tracker.files.contains_key(&path));
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn event(
        tracker: &mut Tracker,
        file: &mut FileState,
        kind: &str,
        payload: Value,
        seconds: u64,
    ) {
        let at: DateTime<Local> = (SystemTime::now() - Duration::from_secs(seconds)).into();
        tracker.consume(
            json!({"type":kind,"timestamp":at.to_rfc3339(),"payload":payload}),
            file,
        );
    }

    #[test]
    fn tokens_are_deduplicated_without_counting_cache_or_reasoning_twice() {
        let mut tracker = Tracker::default();
        let mut file = FileState::default();
        event(
            &mut tracker,
            &mut file,
            "session_meta",
            json!({"id":"one","cwd":r"C:\Projetos\ilha","originator":"Codex Desktop"}),
            5,
        );
        let record = json!({"response_id":"r1","turn_id":"t1","usage":{"input_tokens":100,"cached_input_tokens":80,"output_tokens":20,"reasoning_output_tokens":12}});
        event(
            &mut tracker,
            &mut file,
            "token_usage_record",
            record.clone(),
            2,
        );
        event(&mut tracker, &mut file, "token_usage_record", record, 1);
        let update = tracker.snapshot(SystemTime::now());
        assert_eq!(update.stats.day(Local::now().date_naive()).total(), 120);
        assert_eq!(tracker.records.len(), 1);
        assert_eq!(update.stats.session.unwrap().project, "ilha");
    }

    #[test]
    fn hooks_merge_with_rollouts_and_old_events_cannot_reopen_turns() {
        let mut tracker = Tracker::default();
        let mut file = FileState::default();
        event(
            &mut tracker,
            &mut file,
            "session_meta",
            json!({"id":"one","cwd":r"C:\Projetos\ilha"}),
            10,
        );
        event(
            &mut tracker,
            &mut file,
            "event_msg",
            json!({"type":"task_started","turn_id":"t"}),
            8,
        );
        event(
            &mut tracker,
            &mut file,
            "ilha_hook",
            json!({"event":"PermissionRequest","session_id":"one"}),
            6,
        );
        assert!(tracker.snapshot(SystemTime::now()).stats.waiting);
        event(
            &mut tracker,
            &mut file,
            "ilha_hook",
            json!({"event":"Interrupt","session_id":"one"}),
            1,
        );
        event(
            &mut tracker,
            &mut file,
            "ilha_hook",
            json!({"event":"PreToolUse","session_id":"one","tool_name":"Bash"}),
            7,
        );
        let stats = tracker.snapshot(SystemTime::now()).stats;
        assert!(!stats.active && !stats.waiting && stats.startled);
    }

    #[test]
    fn limits_keep_actual_window_lengths_and_expired_activity_sleeps() {
        let limits = parse_limits(&json!({"primary":{"used_percent":12.1,"window_minutes":300,"resets_at":2000000000},"secondary":{"used_percent":35,"window_minutes":10080}})).unwrap();
        assert_eq!(limits.session.unwrap().span, TimeDelta::hours(5));
        assert_eq!(limits.week.unwrap().percent, 35);
        let mut tracker = Tracker::default();
        let mut file = FileState::default();
        event(
            &mut tracker,
            &mut file,
            "session_meta",
            json!({"id":"one"}),
            4000,
        );
        event(
            &mut tracker,
            &mut file,
            "event_msg",
            json!({"type":"task_started","turn_id":"t"}),
            3600,
        );
        assert!(!tracker.snapshot(SystemTime::now()).stats.active);
        assert!(tracker.next_deadline(SystemTime::now()).is_none());
    }
    #[test]
    fn repeated_legacy_counters_do_not_erase_usage() {
        let mut tracker = Tracker::default();
        let mut file = FileState::default();
        event(
            &mut tracker,
            &mut file,
            "session_meta",
            json!({"id":"one"}),
            10,
        );
        let tokens = json!({"type":"token_count","info":{"total_token_usage":{"input_tokens":100,"cached_input_tokens":80,"output_tokens":20}}});
        event(&mut tracker, &mut file, "event_msg", tokens.clone(), 5);
        event(&mut tracker, &mut file, "event_msg", tokens, 3);
        assert_eq!(
            tracker
                .snapshot(SystemTime::now())
                .stats
                .day(Local::now().date_naive())
                .total(),
            120
        );
    }

    #[test]
    fn incremental_reader_handles_partial_utf8_replay_and_truncation() {
        let path = std::env::temp_dir().join(format!("ilha-codex-{}.jsonl", std::process::id()));
        let at: DateTime<Local> = SystemTime::now().into();
        let line = format!(
            "{}\n",
            json!({"type":"session_meta","timestamp":at.to_rfc3339(),"payload":{"id":"one","cwd":r"C:\Projetos\ação"}})
        );
        let split = line.find('ç').unwrap() + 1;
        std::fs::write(&path, &line.as_bytes()[..split]).unwrap();
        let mut tracker = Tracker::default();
        tracker.read_new(&path);
        assert!(tracker.sessions.is_empty());
        use std::io::Write;
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(&line.as_bytes()[split..])
            .unwrap();
        tracker.read_new(&path);
        tracker.read_new(&path);
        assert_eq!(tracker.sessions["one"].project, "ação");
        std::fs::write(&path, b"\n").unwrap();
        tracker.read_new(&path);
        assert_eq!(tracker.files[&path].offset, 1);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn copied_history_and_internal_subagents_do_not_duplicate_pets_or_tokens() {
        let mut tracker = Tracker::default();
        let mut first = FileState::default();
        let mut fork = FileState::default();
        event(
            &mut tracker,
            &mut first,
            "session_meta",
            json!({"id":"one"}),
            10,
        );
        event(
            &mut tracker,
            &mut fork,
            "session_meta",
            json!({"id":"fork"}),
            10,
        );
        let record = json!({"thread_id":"one","response_id":"r1","usage":{"input_tokens":100,"output_tokens":20}});
        event(
            &mut tracker,
            &mut first,
            "token_usage_record",
            record.clone(),
            6,
        );
        event(&mut tracker, &mut fork, "token_usage_record", record, 5);
        let mut guardian = FileState::default();
        event(
            &mut tracker,
            &mut guardian,
            "session_meta",
            json!({"id":"guard","source":{"subagent":{"other":"guardian"}}}),
            10,
        );
        event(
            &mut tracker,
            &mut guardian,
            "event_msg",
            json!({"type":"task_started"}),
            1,
        );
        let update = tracker.snapshot(SystemTime::now());
        assert_eq!(update.stats.day(Local::now().date_naive()).total(), 120);
        assert!(update.stats.sessions.is_empty());
    }

    #[test]
    fn expired_limits_disappear_without_new_log_writes() {
        let tracker = Tracker {
            limits: Some((
                SystemTime::now(),
                Limits {
                    session: Some(Window {
                        percent: 100,
                        span: TimeDelta::hours(5),
                        resets: Some((SystemTime::now() - Duration::from_secs(5)).into()),
                    }),
                    week: None,
                },
            )),
            ..Default::default()
        };
        assert!(tracker.snapshot(SystemTime::now()).limits.is_none());
        assert!(tracker.next_deadline(SystemTime::now()).is_none());
    }
    #[test]
    fn automatic_review_is_not_a_request_for_the_user() {
        let mut tracker = Tracker::default();
        let mut file = FileState::default();
        event(
            &mut tracker,
            &mut file,
            "session_meta",
            json!({"id":"one"}),
            20,
        );
        event(
            &mut tracker,
            &mut file,
            "event_msg",
            json!({"type":"task_started","turn_id":"t"}),
            18,
        );
        event(
            &mut tracker,
            &mut file,
            "turn_context",
            json!({"approvals_reviewer":"auto_review"}),
            17,
        );
        event(
            &mut tracker,
            &mut file,
            "ilha_hook",
            json!({"event":"PermissionRequest","session_id":"one","turn_id":"t"}),
            15,
        );
        let stats = tracker.snapshot(SystemTime::now()).stats;
        assert!(stats.active);
        assert!(!stats.waiting);
        event(
            &mut tracker,
            &mut file,
            "turn_context",
            json!({"approvals_reviewer":"user"}),
            12,
        );
        event(
            &mut tracker,
            &mut file,
            "ilha_hook",
            json!({"event":"PermissionRequest","session_id":"one","turn_id":"t"}),
            10,
        );
        assert!(tracker.snapshot(SystemTime::now()).stats.waiting);
    }

    #[test]
    fn delayed_completion_clears_approval_but_never_a_newer_request() {
        let mut tracker = Tracker::default();
        let mut file = FileState::default();
        event(
            &mut tracker,
            &mut file,
            "session_meta",
            json!({"id":"one"}),
            20,
        );
        event(
            &mut tracker,
            &mut file,
            "event_msg",
            json!({"type":"task_started","turn_id":"t"}),
            18,
        );
        event(
            &mut tracker,
            &mut file,
            "ilha_hook",
            json!({"event":"PermissionRequest","session_id":"one","turn_id":"t"}),
            15,
        );
        event(
            &mut tracker,
            &mut file,
            "response_item",
            json!({"type":"function_call_output"}),
            8,
        );
        event(
            &mut tracker,
            &mut file,
            "ilha_hook",
            json!({"event":"PostToolUse","session_id":"one","turn_id":"t"}),
            10,
        );
        assert!(!tracker.snapshot(SystemTime::now()).stats.waiting);
        event(
            &mut tracker,
            &mut file,
            "ilha_hook",
            json!({"event":"PermissionRequest","session_id":"one","turn_id":"t"}),
            5,
        );
        event(
            &mut tracker,
            &mut file,
            "ilha_hook",
            json!({"event":"PostToolUse","session_id":"one","turn_id":"t"}),
            7,
        );
        assert!(tracker.snapshot(SystemTime::now()).stats.waiting);
        event(
            &mut tracker,
            &mut file,
            "ilha_hook",
            json!({"event":"PostToolUse","session_id":"one","turn_id":"older-turn"}),
            1,
        );
        assert!(tracker.snapshot(SystemTime::now()).stats.waiting);
    }
    #[test]
    fn hooks_from_another_turn_cannot_mutate_current_activity() {
        let mut tracker = Tracker::default();
        let mut file = FileState::default();
        event(
            &mut tracker,
            &mut file,
            "session_meta",
            json!({"id":"one"}),
            20,
        );
        event(
            &mut tracker,
            &mut file,
            "event_msg",
            json!({"type":"task_started","turn_id":"new"}),
            18,
        );
        event(
            &mut tracker,
            &mut file,
            "ilha_hook",
            json!({"event":"PermissionRequest","session_id":"one","turn_id":"new"}),
            10,
        );
        for name in [
            "Stop",
            "Interrupt",
            "SessionEnd",
            "PreToolUse",
            "PostToolUse",
            "PermissionRequest",
            "PreCompact",
            "PostCompact",
        ] {
            event(
                &mut tracker,
                &mut file,
                "ilha_hook",
                json!({"event":name,"session_id":"one","turn_id":"old","tool_name":"Read","failed":true}),
                1,
            );
            let stats = tracker.snapshot(SystemTime::now()).stats;
            assert!(stats.active && stats.waiting, "{name}");
            assert!(
                !stats.celebrating && !stats.startled && !stats.compacting && !stats.oops,
                "{name}"
            );
            assert_eq!(stats.doing, Doing::Thinking);
        }
        event(
            &mut tracker,
            &mut file,
            "ilha_hook",
            json!({"event":"Stop","session_id":"one","turn_id":"new"}),
            0,
        );
        let stats = tracker.snapshot(SystemTime::now()).stats;
        assert!(!stats.active && !stats.waiting && stats.celebrating);
    }
}
