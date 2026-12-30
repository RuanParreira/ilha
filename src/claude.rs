//! Consumo de tokens do Claude Code, lido dos logs locais.
//!
//! O Claude Code grava cada sessão em `~/.claude/projects/<projeto>/<id>.jsonl`;
//! cada resposta do modelo traz `message.usage`. Na partida lemos os arquivos
//! recentes; depois o `notify` avisa quando um arquivo cresce e lemos só o que
//! foi acrescentado. Nada sai da máquina.
//!
//! Uma mesma resposta aparece em várias linhas (uma por bloco de conteúdo,
//! com o mesmo `usage`), então deduplicamos por `message.id` + `requestId`.
//! Os logs não trazem a porcentagem do limite do plano; só tokens.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveTime, TimeDelta, TimeZone};
use futures::SinkExt;
use futures::channel::mpsc::Sender;
use notify::{RecursiveMode, Watcher};
use serde::Deserialize;

/// Arquivos sem escrita há mais que isso não entram na leitura inicial.
const HISTORY: Duration = Duration::from_secs(8 * 24 * 3600);
/// Quanto do log é lido do disco por vez.
pub(crate) const LOG_BUFFER: usize = 256 * 1024;
/// Por quantos dias guardamos os totais diários.
const HISTORY_DAYS: u64 = 8;
/// Subagentes não fecham turno: sem escrita deles por este tempo = parados.
const ACTIVE_WINDOW: Duration = Duration::from_secs(20);
/// Turno aberto (sem `turn_duration` ainda) segue ativo mesmo sem escrita,
/// por até este tempo: um comando longo não grava nada até terminar. O teto
/// cobre o Claude Code fechado no meio de um turno.
const TURN_CAP: Duration = Duration::from_secs(10 * 60);
/// Quanto dura a comemoração depois que um turno termina.
const CELEBRATE: Duration = Duration::from_secs(4);
/// Quanto dura o susto depois que uma ferramenta falha.
const OOPS: Duration = Duration::from_secs(3);
/// Quanto ele fica sentado depois que você interrompe.
const STARTLED: Duration = Duration::from_secs(3);
/// Marca de "esperando aprovação" mais velha que isso é lixo (Claude Code
/// fechado com o pedido aberto).
const WAITING_CAP: Duration = Duration::from_secs(30 * 60);
/// Idem para "compactando" (uma compactação leva uns minutos no máximo).
const COMPACTING_CAP: Duration = Duration::from_secs(10 * 60);
/// Quanto dura a despedida de uma sessão encerrada (`<sessão>.ended`).
pub const LEAVING: Duration = Duration::from_millis(2100);
/// Quanto dura a limpeza do `/clear` (vassoura, brilho e pulinhos).
pub const CLEARING: Duration = Duration::from_millis(2700);
/// Escrita até este tempo depois do encerramento ainda é o próprio
/// encerramento (o Claude Code grava umas linhas depois do hook; a ilha lê
/// com debounce), não a sessão retomada.
const ENDING_GRACE: Duration = Duration::from_secs(5);
/// Marcas de sessão encerrada mais velhas que isso são apagadas na partida.
/// A sessão nova que o `/clear` abre começa até este tempo depois dele.
const CLEAR_LINK: Duration = Duration::from_secs(10);
const ENDED_KEEP: Duration = Duration::from_secs(24 * 3600);
/// De quanto em quanto tempo apagar as marcas de fim vencidas.
const CLEAN_ENDS: Duration = Duration::from_secs(3600);
/// Onde os hooks do Claude Code marcam pedidos de aprovação abertos
/// (`<sessão>.waiting`), compactações em curso (`<sessão>.compacting`) e
/// sessões encerradas (`<sessão>.ended`): `%LOCALAPPDATA%\Ilha\claude`. Sem
/// `LOCALAPPDATA`, o mesmo caminho a partir da pasta do usuário.
const WAITING_DIR: &str = r"AppData\Local\Ilha\claude";
/// Sem `~/.claude/projects`, de quanto em quanto tempo ver se apareceu (a
/// primeira sessão a cria): a aba Agents surge logo, sem reiniciar a ilha. Um
/// `is_dir` só, barato mesmo para quem nunca instala o Claude Code.
const INSTALL_CHECK: Duration = Duration::from_secs(5);
/// Junta rajadas de escrita (o Claude grava várias linhas seguidas).
const DEBOUNCE: Duration = Duration::from_millis(300);

pub use crate::agents::{AgentStats as ClaudeStats, Doing, LiveSession, Session, Tool, Usage};

/// Nome da ferramenta numa linha com `"type":"tool_use"`.
fn tool_name(line: &str) -> Option<&str> {
    let after = &line[line.find("\"type\":\"tool_use\"")?..];
    let start = after.find("\"name\":\"")? + "\"name\":\"".len();
    let rest = &after[start..];
    Some(&rest[..rest.find('"')?])
}

/// Stream com as estatísticas sempre que mudam (inclusive quando o Claude
/// para de trabalhar).
pub fn watch() -> impl futures::Stream<Item = ClaudeStats> {
    cosmic::iced::stream::channel(4, |mut tx: Sender<ClaudeStats>| async move {
        // `CLAUDE_CONFIG_DIR` muda a pasta do Claude Code (como `CODEX_HOME`).
        let Some(root) = std::env::var_os("CLAUDE_CONFIG_DIR")
            .map(PathBuf::from)
            .or_else(|| std::env::home_dir().map(|h| h.join(".claude")))
            .map(|dir| dir.join("projects"))
        else {
            return;
        };
        // Sem Claude Code ainda: confere de tempos em tempos, para quem o
        // instala com a ilha aberta não precisar reiniciá-la.
        if !root.is_dir() {
            tracing::info!("sem logs do Claude Code");
            while !root.is_dir() {
                tokio::time::sleep(INSTALL_CHECK).await;
            }
        }

        // O watcher é criado antes da leitura inicial para não perder escritas.
        let (events_tx, mut events) = tokio::sync::mpsc::unbounded_channel::<PathBuf>();
        let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(event) = res
                && (event.kind.is_modify() || event.kind.is_create() || event.kind.is_remove())
            {
                for path in event.paths {
                    if path.extension().is_some_and(|e| {
                        e == "jsonl"
                            || e == "waiting"
                            || e == "compacting"
                            || e == "ended"
                            || e == "desktop"
                    }) {
                        let _ = events_tx.send(path);
                    }
                }
            }
        });
        let mut watcher = match watcher {
            Ok(w) => w,
            Err(err) => {
                tracing::warn!(
                    ?err,
                    "observador de arquivos indisponível; consumo do Claude desativado"
                );
                return;
            }
        };
        if let Err(err) = watcher.watch(&root, RecursiveMode::Recursive) {
            tracing::warn!(?err, "não consegui observar a pasta de projetos do Claude");
            return;
        }
        // Pasta dos hooks: criada já para o `notify` poder observá-la.
        let waiting_dir = crate::store::data_path("claude")
            .unwrap_or_else(|| root.join("../../").join(WAITING_DIR));
        forget_old_ends(&waiting_dir);
        if std::fs::create_dir_all(&waiting_dir).is_ok()
            && let Err(err) = watcher.watch(&waiting_dir, RecursiveMode::NonRecursive)
        {
            tracing::warn!(?err, "não consegui observar a pasta dos hooks");
        }

        let scan_root = root.clone();
        let Ok(mut tracker) =
            tokio::task::spawn_blocking(move || Tracker::scan_with(&scan_root, Some(waiting_dir)))
                .await
        else {
            return;
        };

        let mut last = None;
        let mut cleaned = Instant::now();
        loop {
            let stats = tracker.stats();
            if last.as_ref() != Some(&stats) {
                if tx.send(stats.clone()).await.is_err() {
                    return;
                }
                last = Some(stats);
            }

            // Ativo: acorda quando a janela de atividade acabar.
            let idle_at = tracker.idle_at();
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
                    // Com a ilha semanas no ar, a limpeza da partida não basta:
                    // cada sessão encerrada deixa uma marca, e `marks` lê todas.
                    let clean = cleaned.elapsed() >= CLEAN_ENDS;
                    if clean {
                        cleaned = Instant::now();
                    }
                    tracker = tokio::task::spawn_blocking(move || {
                        if clean && let Some(dir) = &tracker.waiting_dir {
                            forget_old_ends(dir);
                        }
                        for path in changed.iter().filter(|p| p.extension().is_some_and(|e| e == "jsonl")) {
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

/// Apaga marcas de sessão encerrada antigas (uma por sessão, se acumulariam).
fn forget_old_ends(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for path in entries.flatten().map(|e| e.path()) {
        let old = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().unwrap_or_default() > ENDED_KEEP);
        if old && path.extension().is_some_and(|e| e == "ended") {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn is_subagent(path: &Path) -> bool {
    path.components().any(|c| c.as_os_str() == "subagents")
}

#[derive(Default)]
struct FileState {
    /// Turno em andamento: prompt ou resposta vista, sem o fim do turno.
    turn_open: bool,
    /// Quando o turno aberto começou (do log: a ilha pode reiniciar no meio).
    turn_started: Option<SystemTime>,
    /// Última escrita vista ao vivo neste arquivo.
    live_write: Option<Instant>,
    /// Bytes já lidos.
    offset: u64,
    /// Linha incompleta no fim da última leitura.
    partial: Vec<u8>,
    project: Option<String>,
    desktop: bool,
    /// Título da sessão (linha `ai-title` ou `custom-title`).
    title: Option<String>,
    /// O título veio de `custom-title`: o gerado não o substitui.
    named: bool,
    /// Hora da primeira linha do log (início da sessão).
    started: Option<SystemTime>,
}

impl FileState {
    /// Até quando este arquivo deixa o Claude ativo: turno aberto (com teto)
    /// ou, em subagentes, que não fecham turno, só a escrita recente.
    fn active_until(&self, path: &Path) -> Option<Instant> {
        let at = self.live_write?;
        if is_subagent(path) {
            Some(at + ACTIVE_WINDOW)
        } else {
            self.turn_open.then_some(at + TURN_CAP)
        }
    }
}

struct Message {
    day: NaiveDate,
    at: SystemTime,
    /// Sessão da resposta (os subagentes contam para a que os chamou).
    session: String,
    usage: Usage,
}

#[derive(Default)]
struct Tracker {
    files: HashMap<PathBuf, FileState>,
    /// `message.id` + `requestId` → resposta.
    messages: HashMap<String, Message>,
    /// Arquivo da sessão atual (o escrito por último).
    current: Option<PathBuf>,
    /// Hora da última escrita (ao vivo ou, na partida, data do arquivo).
    last_activity: Option<DateTime<Local>>,
    /// Eventos ao vivo de cada sessão, pelo id.
    pulses: HashMap<String, Pulse>,
    waiting_dir: Option<PathBuf>,
}

/// O que aconteceu por último numa sessão.
#[derive(Default)]
struct Pulse {
    doing: Doing,
    /// Quando um turno terminou ao vivo por último.
    turn_ended: Option<Instant>,
    /// Quando uma ferramenta falhou ao vivo por último.
    failed: Option<Instant>,
    /// Quando você interrompeu um turno ao vivo por último.
    interrupted: Option<Instant>,
}

/// Id da sessão de um log: o nome do arquivo, ou, nos subagentes
/// (`<sessão>/subagents/*.jsonl`), o da pasta da sessão.
fn session_id(path: &Path) -> String {
    let dir = path.parent().filter(|_| is_subagent(path));
    dir.and_then(Path::parent)
        .and_then(Path::file_name)
        .or_else(|| path.file_stem())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl Tracker {
    #[cfg(test)]
    fn scan(root: &Path) -> Self {
        Self::scan_with(root, None)
    }

    /// Com a pasta das marcas já na leitura inicial: uma recusa gravada com
    /// a ilha fora do ar ainda apaga a espera que ficou para trás.
    fn scan_with(root: &Path, waiting_dir: Option<PathBuf>) -> Self {
        let mut tracker = Tracker {
            waiting_dir,
            ..Tracker::default()
        };
        let now = SystemTime::now();
        let mut newest: Option<(SystemTime, PathBuf)> = None;
        // Há quanto tempo cada arquivo lido foi escrito.
        let mut ages = HashMap::new();
        for path in jsonl_files(root) {
            let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            let recent =
                modified.is_some_and(|t| now.duration_since(t).unwrap_or_default() < HISTORY);
            if recent {
                tracker.read_new(&path);
                if let Some(t) = modified {
                    ages.insert(path.clone(), now.duration_since(t).unwrap_or_default());
                }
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
        // A leitura inicial não conta como evento (comemorar, susto...). Mas
        // um turno ainda aberto (a ilha reiniciou no meio dele) segue ativo,
        // contando da última escrita de verdade.
        for pulse in tracker.pulses.values_mut() {
            *pulse = Pulse {
                doing: pulse.doing,
                ..Default::default()
            };
        }
        for (path, state) in &mut tracker.files {
            state.live_write = ages
                .get(path)
                .and_then(|age| Instant::now().checked_sub(*age));
        }
        tracker.last_activity = newest.as_ref().map(|(t, _)| DateTime::<Local>::from(*t));
        tracker.current = newest.map(|(_, path)| path);
        tracker
    }

    fn read_new(&mut self, path: &Path) {
        let mut file = match File::open(path) {
            Ok(file) => file,
            // Log apagado (o Claude Code limpa os antigos): esquece o arquivo,
            // senão a lista só cresceria com a ilha semanas no ar.
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                self.files.remove(path);
                return;
            }
            Err(_) => return,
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
        if file.seek(SeekFrom::Start(state.offset)).is_err() {
            return;
        }
        let mut log = BufReader::with_capacity(LOG_BUFFER, file);
        let mut bytes = std::mem::take(&mut state.partial);

        let oldest = Local::now().date_naive() - chrono::Days::new(HISTORY_DAYS);
        let pulse = self.pulses.entry(session_id(path)).or_default();
        let mut interrupted_at: Option<SystemTime> = None;
        while next_line(&mut log, &mut bytes, &mut state.offset) {
            let Ok(line) = std::str::from_utf8(&bytes) else {
                continue;
            };
            // Cópias do pedido à API repetem a conversa inteira (inclusive
            // interrupções antigas): nada a aprender delas.
            if line.contains("\"type\":\"api-request") {
                continue;
            }
            if state.started.is_none() && line.contains("\"timestamp\"") {
                state.started = line_time(line);
            }
            // O desktop (e o `/rename`) grava `custom-title`, que vale mais
            // que o título gerado.
            if line.contains("\"type\":\"ai-title\"") || line.contains("\"type\":\"custom-title\"")
            {
                if let Ok(t) = serde_json::from_str::<Title>(line) {
                    if let Some(custom) = t.custom_title {
                        state.title = Some(custom);
                        state.named = true;
                    } else if let (Some(ai), false) = (t.ai_title, state.named) {
                        state.title = Some(ai);
                    }
                }
                continue;
            }
            // Filtro barato antes do JSON: só interessam respostas e o cwd.
            let has_usage = line.contains("\"usage\"");
            // Fim do turno ou interrompido: parado de verdade.
            // Sessões do Claude Desktop nem sempre gravam `turn_duration`; o
            // resumo dos hooks de Stop (os da ilha garantem que existe) também
            // fecha, a não ser que um hook tenha mandado o modelo continuar.
            let stop = line.contains("\"subtype\":\"stop_hook_summary\"")
                && !line.contains("\"preventedContinuation\":true");
            if line.contains("\"subtype\":\"turn_duration\"") || stop {
                // Os dois chegam no mesmo turno: comemora uma vez só.
                if state.turn_open {
                    pulse.turn_ended = Some(Instant::now());
                }
                state.turn_open = false;
                continue;
            }
            // Compactar não é turno (nem motivo para comemorar): o `/compact`
            // digitado abre um, que fecha aqui.
            if line.contains("\"subtype\":\"compact_boundary\"") {
                state.turn_open = false;
                continue;
            }
            if line.contains("\"text\":\"[Request interrupted by user") {
                // Negar um pedido de aprovação também grava isto e não roda
                // nenhum hook que apague a marca de espera.
                interrupted_at = interrupted_at.max(line_time(line));
                state.turn_open = false;
                pulse.interrupted = Some(Instant::now());
                // Interromper uma ferramenta grava antes um resultado com
                // erro (a recusa): é você, não uma falha.
                pulse.failed = None;
                continue;
            }
            // Comandos locais (`/compact`, `/model`...) gravam linhas "user"
            // mas não são um turno: nenhum `turn_duration` viria fechá-lo.
            // O resumo da compactação e linhas "meta" também não são prompt.
            let local = line.contains("\"content\":\"<command-name>")
                || line.contains("\"content\":\"<local-command-")
                || line.contains("\"isCompactSummary\":true")
                || line.contains("\"isMeta\":true");
            let user = line.contains("\"type\":\"user\"") && !local;
            if (has_usage || user) && !is_subagent(path) {
                if !state.turn_open {
                    state.turn_started = Some(line_time(line).unwrap_or_else(SystemTime::now));
                }
                state.turn_open = true;
            }
            // Cada resposta vem numa linha por bloco; dentro de strings as
            // aspas vêm escapadas, então a substring só casa com o campo.
            if has_usage {
                pulse.doing = match tool_name(line) {
                    Some(name) => Doing::Tool(Tool::from_name(name)),
                    None => Doing::Thinking,
                };
            } else if user {
                pulse.doing = Doing::Thinking;
            }
            // Resultado de ferramenta com erro (inclui pedido negado). Só as
            // linhas com `toolUseResult`: há cópias do pedido à API no log.
            if line.contains("\"is_error\":true") && line.contains("\"toolUseResult\"") {
                pulse.failed = Some(Instant::now());
            }
            let has_source = line.contains("\"entrypoint\"");
            if !has_usage && !has_source && (state.project.is_some() || !line.contains("\"cwd\"")) {
                continue;
            }
            let Ok(entry) = serde_json::from_str::<Line>(line) else {
                continue;
            };
            if let Some(entrypoint) = &entry.entrypoint {
                state.desktop = desktop_entrypoint(entrypoint);
            }
            if let Some(cwd) = &entry.cwd {
                state.project = Some(project_name(cwd));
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
                    at: ts.into(),
                    session: session_id(path),
                    usage: Usage {
                        input: raw.input_tokens,
                        output: raw.output_tokens,
                        cache_write: raw.cache_creation_input_tokens,
                        cache_read: raw.cache_read_input_tokens,
                    },
                },
            );
        }
        bytes.shrink_to_fit();
        state.partial = bytes;
        if let (Some(at), Some(dir)) = (interrupted_at, &self.waiting_dir) {
            clear_waiting(dir, &session_id(path), at);
        }
        // O processo roda por semanas: esquece os dias que saíram da janela.
        self.messages.retain(|_, m| m.day >= oldest);
        self.current = Some(path.to_owned());
        if let Some(state) = self.files.get_mut(path) {
            state.live_write = Some(Instant::now());
        }
        self.last_activity = Some(Local::now());
    }

    /// Próximo prazo em que a pose muda sozinha: fim de um turno sem escrita
    /// (teto), de uma comemoração, de um susto... O mais próximo, não o mais
    /// distante: com outra sessão de turno aberto, o fim da comemoração de
    /// uma passaria despercebido por até 10 min.
    fn idle_at(&self) -> Option<Instant> {
        let now = Instant::now();
        let ends = self.pulses.values().flat_map(|p| {
            [
                p.turn_ended.map(|at| at + CELEBRATE),
                p.failed.map(|at| at + OOPS),
                p.interrupted.map(|at| at + STARTLED),
            ]
        });
        // Marcas velhas demais deixam de valer sozinhas.
        let expiring = [("waiting", WAITING_CAP), ("compacting", COMPACTING_CAP)]
            .into_iter()
            .flat_map(|(ext, cap)| {
                self.marks(ext, cap).into_values().filter_map(move |at| {
                    Some(now + cap.checked_sub(at.elapsed().unwrap_or_default())?)
                })
            });
        let leaving = self.ended().into_iter().filter_map(|(id, at)| {
            let left = self.farewell_left(&id, at)?;
            Some(now + left)
        });
        self.files
            .iter()
            .filter_map(|(path, f)| f.active_until(path))
            .chain(ends.flatten())
            .chain(leaving)
            .chain(expiring)
            .filter(|at| *at > now)
            .min()
    }

    /// Sessões com algum arquivo com turno aberto (ou subagente escrevendo),
    /// fora as encerradas (sair no meio do turno não grava o fim dele).
    fn active(&self, ended: &HashMap<String, SystemTime>) -> HashSet<String> {
        let now = Instant::now();
        self.files
            .iter()
            .filter(|(path, f)| f.active_until(path).is_some_and(|at| at > now))
            .map(|(path, _)| session_id(path))
            .filter(|id| !ended.contains_key(id))
            .collect()
    }

    /// Sessões com turno aberto.
    fn open(&self) -> HashSet<String> {
        self.files
            .iter()
            .filter(|(_, f)| f.turn_open)
            .map(|(path, _)| session_id(path))
            .collect()
    }

    /// Sessões com marca `.<ext>` mais nova que `cap` na pasta dos hooks, e
    /// quando cada marca foi feita.
    fn marks(&self, ext: &str, cap: Duration) -> HashMap<String, SystemTime> {
        let Some(entries) = self
            .waiting_dir
            .as_ref()
            .and_then(|d| std::fs::read_dir(d).ok())
        else {
            return HashMap::new();
        };
        entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == ext))
            .filter_map(|p| {
                let at = std::fs::metadata(&p).and_then(|m| m.modified()).ok()?;
                let id = p.file_stem()?.to_string_lossy().into_owned();
                (at.elapsed().unwrap_or_default() < cap).then_some((id, at))
            })
            .collect()
    }

    fn marked(&self, ext: &str, cap: Duration) -> HashSet<String> {
        self.marks(ext, cap).into_keys().collect()
    }

    /// Sessões encerradas (hook `SessionEnd`) e quando; não vale se a sessão
    /// escreveu depois (foi retomada).
    fn ended(&self) -> HashMap<String, SystemTime> {
        let mut ended = self.marks("ended", ENDED_KEEP);
        ended.retain(|id, at| {
            // Só sessões que têm log: consultas e sessões em segundo plano
            // (`claude -p` sem persistência) também rodam o hook.
            if !self.files.keys().any(|p| session_id(p) == *id) {
                return false;
            }
            let age = at.elapsed().unwrap_or_default();
            let Some(after) = age.checked_sub(ENDING_GRACE) else {
                return true;
            };
            !self.files.iter().any(|(path, f)| {
                f.live_write.is_some_and(|w| w.elapsed() < after) && session_id(path) == *id
            })
        });
        ended
    }

    /// A sessão encerrou por `/clear`: o hook grava o motivo na marca.
    fn cleared(&self, id: &str) -> bool {
        self.waiting_dir
            .as_ref()
            .and_then(|d| std::fs::read_to_string(d.join(format!("{id}.ended"))).ok())
            .is_some_and(|reason| reason.trim() == "clear")
    }

    /// Quanto falta da despedida da sessão encerrada em `at`. Só lê o motivo
    /// na marca (despedida ou limpeza) se ainda pode estar nela.
    fn farewell_left(&self, id: &str, at: SystemTime) -> Option<Duration> {
        let age = at.elapsed().unwrap_or_default();
        if age >= CLEARING.max(LEAVING) {
            return None;
        }
        let total = if self.cleared(id) { CLEARING } else { LEAVING };
        total.checked_sub(age).filter(|left| !left.is_zero())
    }

    /// Log principal de uma sessão.
    /// Tokens de saída da sessão `id` desde `since`.
    fn turn_output(&self, id: &str, since: SystemTime) -> u64 {
        self.messages
            .values()
            .filter(|m| m.session == id && m.at >= since)
            .map(|m| m.usage.output)
            .sum()
    }

    fn main_file(&self, id: &str) -> Option<&FileState> {
        self.files
            .iter()
            .find(|(path, _)| !is_subagent(path) && session_id(path) == id)
            .map(|(_, f)| f)
    }

    /// Sessão encerrada por `/clear` que esta continua: mesma pasta, e
    /// esta começou logo depois do `/clear`.
    fn predecessor(&self, id: &str, clears: &HashMap<String, SystemTime>) -> Option<String> {
        let (path, file) = self
            .files
            .iter()
            .find(|(p, _)| !is_subagent(p) && session_id(p) == id)?;
        let started = file.started?;
        let dir = path.parent()?;
        let near = |t: SystemTime, at: SystemTime| {
            t + Duration::from_secs(2) >= at && t <= at + CLEAR_LINK
        };
        let gap =
            |t: SystemTime, at: SystemTime| t.duration_since(at).unwrap_or_else(|e| e.duration());
        let (prev, at) = clears
            .iter()
            .filter(|(prev, at)| {
                *prev != id
                    && near(started, **at)
                    && self.files.keys().any(|p| {
                        !is_subagent(p) && session_id(p) == **prev && p.parent() == Some(dir)
                    })
            })
            .min_by_key(|(_, at)| gap(started, **at))?;
        // O `/clear` abre uma sessão só: se outra da mesma pasta (outro
        // terminal) começou mais perto dele, a continuação é ela.
        let closest = self
            .files
            .iter()
            .filter(|(p, _)| !is_subagent(p) && p.parent() == Some(dir))
            .filter(|(p, _)| session_id(p) != *prev)
            .filter_map(|(p, f)| {
                let t = f.started.filter(|t| near(*t, *at))?;
                Some((gap(t, *at), session_id(p)))
            })
            .min()?;
        (closest.1 == id).then(|| prev.clone())
    }

    /// Ids da cadeia de `/clear` antes de `id`, do mais recente ao primeiro.
    fn ancestors(&self, id: &str, clears: &HashMap<String, SystemTime>) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut cur = id.to_owned();
        while let Some(prev) = self.predecessor(&cur, clears) {
            if prev == id || out.contains(&prev) {
                break;
            }
            out.push(prev.clone());
            cur = prev;
        }
        out
    }

    fn sessions(
        &self,
        active: &HashSet<String>,
        waiting: &HashSet<String>,
        compacting: &HashSet<String>,
        leaving: &HashMap<String, SystemTime>,
    ) -> Vec<LiveSession> {
        let open = self.open();
        let recent = |at: Option<Instant>, d: Duration| at.is_some_and(|at| at.elapsed() < d);
        let ids: HashSet<&String> = active
            .iter()
            .chain(waiting)
            .chain(compacting)
            .chain(leaving.keys())
            .chain(self.pulses.keys())
            .collect();
        let mut out: Vec<LiveSession> = ids
            .into_iter()
            .map(|id| {
                let pulse = self.pulses.get(id);
                let at = |f: fn(&Pulse) -> Option<Instant>| pulse.and_then(f);
                // Comemora/assusta só se nada recomeçou depois.
                let idle = !open.contains(id);
                let since = self
                    .main_file(id)
                    .filter(|f| f.turn_open)
                    .and_then(|f| f.turn_started);
                LiveSession {
                    provider: crate::agents::Provider::Claude,
                    desktop: self.main_file(id).is_some_and(|f| f.desktop)
                        || self
                            .waiting_dir
                            .as_ref()
                            .is_some_and(|dir| dir.join(format!("{id}.desktop")).is_file()),
                    id: id.clone(),
                    project: self
                        .main_file(id)
                        .and_then(|f| f.project.clone())
                        .unwrap_or_else(|| "?".to_owned()),
                    title: self.main_file(id).and_then(|f| f.title.clone()),
                    active: active.contains(id),
                    since,
                    turn_output: since.map_or(0, |since| self.turn_output(id, since)),
                    doing: pulse.map(|p| p.doing).unwrap_or_default(),
                    waiting: waiting.contains(id),
                    compacting: compacting.contains(id),
                    celebrating: idle && recent(at(|p| p.turn_ended), CELEBRATE),
                    oops: recent(at(|p| p.failed), OOPS),
                    startled: idle && recent(at(|p| p.interrupted), STARTLED),
                    ended: leaving.get(id).copied(),
                    cleared: leaving.contains_key(id) && self.cleared(id),
                    follows: None,
                }
            })
            .filter(|s| {
                s.active
                    || s.waiting
                    || s.compacting
                    || s.celebrating
                    || s.oops
                    || s.startled
                    || s.ended.is_some()
            })
            .collect();
        // `/clear` seguido de outra coisa (ex.: `/exit`): a sessão limpa e a
        // nova são o mesmo terminal, um pet só, o da nova.
        let mut clears = self.marks("ended", ENDED_KEEP);
        clears.retain(|id, _| self.cleared(id));
        let mut gone: HashSet<String> = HashSet::new();
        if !clears.is_empty() {
            for s in &mut out {
                let chain = self.ancestors(&s.id, &clears);
                s.follows = chain.last().cloned();
                gone.extend(chain);
            }
        }
        out.retain(|s| !gone.contains(&s.id));
        out.sort_by(|a, b| (&a.project, &a.id).cmp(&(&b.project, &b.id)));
        out
    }

    fn stats(&self) -> ClaudeStats {
        let mut by_day: BTreeMap<NaiveDate, Usage> = BTreeMap::new();
        for msg in self.messages.values() {
            by_day.entry(msg.day).or_default().add(&msg.usage);
        }

        let ended = self.ended();
        let active = self.active(&ended);
        let mut waiting = self.marked("waiting", WAITING_CAP);
        let mut compacting = self.marked("compacting", COMPACTING_CAP);
        waiting.retain(|id| !ended.contains_key(id));
        compacting.retain(|id| !ended.contains_key(id));
        let gone: HashSet<&String> = ended.keys().collect();
        // Turno aberto de sessão encerrada não segura a comemoração das outras.
        let any_open = self
            .files
            .iter()
            .any(|(path, f)| f.turn_open && !gone.contains(&session_id(path)));
        let leaving: HashMap<String, SystemTime> = ended
            .iter()
            .map(|(id, at)| (id.clone(), *at))
            .filter(|(id, at)| self.farewell_left(id, *at).is_some())
            .collect();
        let sessions = self.sessions(&active, &waiting, &compacting, &leaving);
        // Pose e metadados vêm da mesma sessão; um log parado não substitui trabalho ativo.
        let representative = sessions.iter().max_by_key(|s| {
            (
                s.waiting,
                s.compacting,
                s.oops,
                s.active,
                s.ended.is_some(),
                s.startled,
                s.celebrating,
                self.main_file(&s.id).and_then(|f| f.live_write),
                &s.id,
            )
        });
        let selected = representative
            .map(|s| s.id.clone())
            .or_else(|| self.current.as_ref().map(|path| session_id(path)));
        let session = selected.as_ref().map(|id| {
            let mut usage = Usage::default();
            for msg in self.messages.values().filter(|m| &m.session == id) {
                usage.add(&msg.usage);
            }
            let main = self.main_file(id);
            Session {
                project: main
                    .and_then(|f| f.project.clone())
                    .or_else(|| {
                        self.current
                            .as_ref()
                            .filter(|path| session_id(path) == *id)
                            .and_then(|path| self.files.get(path))
                            .and_then(|f| f.project.clone())
                    })
                    .or_else(|| representative.map(|s| s.project.clone()))
                    .unwrap_or_else(|| "?".to_owned()),
                title: main.and_then(|f| f.title.clone()),
                usage,
            }
        });
        let latest = |f: fn(&Pulse) -> Option<Instant>| self.pulses.values().filter_map(f).max();
        let recent = |at: Option<Instant>, d: Duration| at.is_some_and(|at| at.elapsed() < d);
        ClaudeStats {
            provider: crate::agents::Provider::Claude,
            by_day,
            session,
            active: !active.is_empty(),
            doing: representative.map(|s| s.doing).unwrap_or_default(),
            waiting: !waiting.is_empty(),
            compacting: !compacting.is_empty(),
            // Comemora só se nada recomeçou depois do fim do turno.
            celebrating: !any_open && recent(latest(|p| p.turn_ended), CELEBRATE),
            oops: recent(latest(|p| p.failed), OOPS),
            startled: !any_open && recent(latest(|p| p.interrupted), STARTLED),
            last_activity: self.last_activity,
            sessions,
            cleared: leaving
                .iter()
                .max_by_key(|(_, at)| **at)
                .is_some_and(|(id, _)| self.cleared(id)),
            leaving: leaving.into_values().max(),
        }
    }
}

/// Lê a próxima linha inteira do log para `line`, uma por vez: há sessões de
/// centenas de MB. `false` no fim (ou num erro), com a linha incompleta, se
/// houver, em `line`: passada de volta depois, ela continua de onde parou.
pub(crate) fn next_line(log: &mut impl BufRead, line: &mut Vec<u8>, offset: &mut u64) -> bool {
    if line.ends_with(b"\n") {
        line.clear();
    }
    let had = line.len();
    // Num erro, o que já veio está em `line` e conta no `offset`.
    let _ = log.read_until(b'\n', line);
    *offset += (line.len() - had) as u64;
    line.ends_with(b"\n")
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

/// Apaga a marca de espera criada até `at` (uma interrupção no log). Marca
/// mais nova é um pedido de aprovação posterior: fica.
fn clear_waiting(dir: &Path, id: &str, at: SystemTime) {
    let mark = dir.join(format!("{id}.waiting"));
    let made = std::fs::metadata(&mark).and_then(|m| m.modified());
    if made.is_ok_and(|made| made <= at) {
        let _ = std::fs::remove_file(mark);
    }
}

/// Última pasta do `cwd`; conversas avulsas do Claude Desktop rodam numa
/// pasta temporária (`scratch-<data>-<id>`) e viram só "Desktop".
fn project_name(cwd: &str) -> String {
    // Por trecho do caminho: no Windows fica em `...\Claude-Data\...\scratch-workspaces\...`.
    if cwd
        .split(['/', '\\'])
        .any(|part| part == "scratch-workspaces")
    {
        return "Desktop".to_owned();
    }
    Path::new(cwd)
        .file_name()
        .map_or_else(|| cwd.to_owned(), |n| n.to_string_lossy().into_owned())
}

/// Superfícies locais conhecidas do runtime incorporado ao Claude Desktop.
fn desktop_entrypoint(entrypoint: &str) -> bool {
    matches!(
        entrypoint,
        "claude-desktop" | "claude-desktop-3p" | "local-agent" | "local_agent"
    )
}

/// Hora gravada numa linha do log.
fn line_time(line: &str) -> Option<SystemTime> {
    let entry = serde_json::from_str::<Line>(line).ok()?;
    let at = DateTime::parse_from_rfc3339(&entry.timestamp?).ok()?;
    Some(at.into())
}

#[derive(Deserialize)]
struct Line {
    timestamp: Option<String>,
    #[serde(rename = "requestId")]
    request_id: Option<String>,
    cwd: Option<String>,
    entrypoint: Option<String>,
    message: Option<LineMessage>,
}

#[derive(Deserialize)]
struct Title {
    #[serde(rename = "aiTitle")]
    ai_title: Option<String>,
    #[serde(rename = "customTitle")]
    custom_title: Option<String>,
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

/// Uso de uma janela do plano (sessão de 5 h ou semana).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    pub percent: u8,
    /// Quando zera.
    pub resets: Option<DateTime<Local>>,
    /// Duração da janela (5 h ou 7 dias).
    pub span: TimeDelta,
}

impl Window {
    /// Sem horário conhecido, mantém o dado; uma janela vencida precisa de nova leitura.
    pub fn is_current(&self, now: DateTime<Local>) -> bool {
        self.resets.is_none_or(|reset| reset > now)
    }

    /// Quanto falta para zerar.
    pub fn left(&self, now: DateTime<Local>) -> Option<TimeDelta> {
        self.resets.map(|r| (r - now).max(TimeDelta::zero()))
    }
}

const SESSION_SPAN: TimeDelta = TimeDelta::hours(5);
const WEEK_SPAN: TimeDelta = TimeDelta::days(7);

/// Limites do plano, como o `/usage` do Claude Code mostra.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Limits {
    pub session: Option<Window>,
    pub week: Option<Window>,
}

impl Limits {
    /// Alguma janela passou de 90% sem ter acabado: o Claude fica cansado.
    pub fn nearly_out(&self) -> bool {
        let now = Local::now();
        !self.exhausted()
            && [&self.session, &self.week].iter().any(|w| {
                w.as_ref()
                    .is_some_and(|w| w.is_current(now) && w.percent >= 90)
            })
    }

    /// Alguma janela chegou a 100%: o Claude não responde até zerar.
    pub fn exhausted(&self) -> bool {
        let now = Local::now();
        [&self.session, &self.week].iter().any(|w| {
            w.as_ref()
                .is_some_and(|w| w.is_current(now) && w.percent >= 100)
        })
    }
}

/// Pergunta os limites ao próprio Claude Code (`claude -p /usage`): ele
/// consulta a conta com o login dele; a ilha não toca na credencial nem na
/// rede. `/usage` é um comando local, não manda mensagem ao modelo, e
/// `--no-session-persistence` evita um log novo (que pareceria atividade).
///
/// Com `logged_out` (a última consulta achou o login vencido), roda antes só o
/// `claude auth status`, bem mais leve, e para aí enquanto o login não voltar.
pub async fn fetch_limits(logged_out: bool) -> Result<Limits, Unavailable> {
    let home = std::env::home_dir().ok_or(Unavailable::Other)?;
    // O instalador nativo põe o `claude` em `~/.local/bin`, que nem sempre
    // está no PATH da ilha.
    let local = home.join(".local/bin/claude.exe");
    // Instalado pelo npm, no Windows é um `claude.cmd`, que o `Command` não
    // acha pelo PATH só com o nome.
    let npm = std::env::var_os("APPDATA")
        .map(|dir| std::path::Path::new(&dir).join("npm").join("claude.cmd"))
        .filter(|path| path.is_file());
    let program = if local.is_file() {
        local.into_os_string()
    } else if let Some(npm) = npm {
        npm.into_os_string()
    } else if let Some(found) =
        std::env::var_os("PATH").and_then(|paths| find_claude(std::env::split_paths(&paths)))
    {
        found.into_os_string()
    } else {
        "claude".into()
    };
    if logged_out && why_unavailable(&program).await == Unavailable::Login {
        return Err(Unavailable::Login);
    }
    let mut cmd = tokio::process::Command::new(&program);
    // Sem hooks: senão o `SessionEnd` do usuário marcava esta consulta como
    // uma sessão encerrada (e aparecia um slime se despedindo).
    cmd.args([
        "-p",
        "--no-session-persistence",
        "--settings",
        r#"{"disableAllHooks":true}"#,
        "/usage",
    ])
    .current_dir(home)
    .stdin(std::process::Stdio::null())
    .kill_on_drop(true);
    // Sem isso o Windows abre uma janela de console a cada consulta.
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let output = match tokio::time::timeout(Duration::from_secs(60), cmd.output()).await {
        Ok(Ok(out)) if out.status.success() => out,
        Ok(Ok(out)) => {
            tracing::warn!(status = ?out.status, "`claude /usage` falhou");
            return Err(why_unavailable(&program).await);
        }
        // Só o Claude Desktop (sem o CLI): o `claude.exe` dele muda de pasta a
        // cada versão e tem outro login, então não serve para a consulta.
        Ok(Err(err)) if err.kind() == std::io::ErrorKind::NotFound => {
            tracing::info!("Claude Code CLI não instalado");
            return Err(Unavailable::NoCli);
        }
        Ok(Err(err)) => {
            tracing::warn!(?err, "não consegui rodar `claude`");
            return Err(Unavailable::Other);
        }
        Err(_) => {
            tracing::warn!("`claude /usage` demorou demais");
            return Err(Unavailable::Other);
        }
    };
    match parse_limits(&String::from_utf8_lossy(&output.stdout), Local::now()) {
        Some(limits) => Ok(limits),
        None => {
            tracing::info!("`claude /usage` sem limites (conta sem plano ou endpoint limitado)");
            Err(why_unavailable(&program).await)
        }
    }
}

/// Sem login, o `/usage` não acusa erro: mostra só o custo da sessão. O
/// `claude auth status` diz se o login do CLI ainda vale.
async fn why_unavailable(program: &std::ffi::OsStr) -> Unavailable {
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(["auth", "status"])
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    match tokio::time::timeout(Duration::from_secs(20), cmd.output()).await {
        Ok(Ok(out)) if logged_out(&String::from_utf8_lossy(&out.stdout)) => Unavailable::Login,
        _ => Unavailable::Other,
    }
}

/// O `claude` no PATH. Só pelo nome, o `Command` procura apenas `.exe`, e o
/// pnpm, o nvm ou outro prefixo do npm instalam um `claude.cmd`.
fn find_claude(dirs: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    dirs.flat_map(|dir| [dir.join("claude.exe"), dir.join("claude.cmd")])
        .find(|path| path.is_file())
}

/// `"loggedIn": false` na saída JSON do `claude auth status`.
fn logged_out(status: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(status)
        .is_ok_and(|value| value["loggedIn"] == serde_json::Value::Bool(false))
}

/// Por que os limites não vieram.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unavailable {
    /// Sem o Claude Code CLI, que é quem consulta os limites.
    NoCli,
    /// O login do CLI expirou ou foi desfeito: `claude auth login` resolve.
    Login,
    Other,
}

/// Lê as linhas `Current session: 68% used · resets Oct 28, 6:19pm (...)` e
/// `Current week (all models): 22% used · resets Nov 2, 1:59pm (...)`.
fn parse_limits(text: &str, now: DateTime<Local>) -> Option<Limits> {
    let mut limits = Limits::default();
    for line in text.lines().map(str::trim) {
        let Some((label, rest)) = line.split_once(':') else {
            continue;
        };
        let (slot, span) = match label {
            "Current session" => (&mut limits.session, SESSION_SPAN),
            "Current week (all models)" => (&mut limits.week, WEEK_SPAN),
            _ => continue,
        };
        let Some(percent) = rest
            .trim_start()
            .split_once('%')
            .and_then(|(n, _)| n.trim().parse::<u8>().ok())
        else {
            continue;
        };
        let resets = rest
            .split_once("resets ")
            .and_then(|(_, r)| parse_reset(r.split(" (").next().unwrap_or(r), now));
        *slot = Some(Window {
            percent,
            resets,
            span,
        });
    }
    (limits.session.is_some() || limits.week.is_some()).then_some(limits)
}

const MONTHS_EN: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const MONTHS_PT: [&str; 12] = [
    "jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez",
];

/// "Oct 28, 6:19pm" ou só "6:19pm" (hora local). O ano não vem: é o próximo
/// em que a data ainda não passou.
fn parse_reset(text: &str, now: DateTime<Local>) -> Option<DateTime<Local>> {
    let (date, time) = match text.rsplit_once(", ") {
        Some((date, time)) => (Some(date), time),
        None => (None, text),
    };
    let (time, pm) = match time.strip_suffix("pm") {
        Some(t) => (t, true),
        None => (time.strip_suffix("am")?, false),
    };
    // Hora cheia vem sem os minutos: "2pm".
    let (h, m) = time.split_once(':').unwrap_or((time, "0"));
    let hour = h.trim().parse::<u32>().ok()? % 12 + if pm { 12 } else { 0 };
    let time = NaiveTime::from_hms_opt(hour, m.trim().parse().ok()?, 0)?;
    let today = now.date_naive();
    let day = match date {
        None => today,
        Some(date) => {
            let (month, day) = date.split_once(' ')?;
            let month = MONTHS_EN.iter().position(|m| *m == month)? as u32 + 1;
            NaiveDate::from_ymd_opt(now.year(), month, day.trim().parse().ok()?)?
        }
    };
    let at = |day: NaiveDate| Local.from_local_datetime(&day.and_time(time)).earliest();
    let reset = at(day)?;
    match date {
        // Só a hora, e já passou: é amanhã.
        None if reset < now => at(today.succ_opt()?),
        // Passou há mais de um dia: é a mesma data do ano que vem.
        Some(_) if reset + TimeDelta::days(1) < now => at(day.with_year(now.year() + 1)?),
        _ => Some(reset),
    }
}

/// Tempo até zerar: "1h 49m", "3d 3h", "12m".
pub fn fmt_left(left: TimeDelta) -> String {
    let minutes = left.num_minutes();
    match minutes {
        ..60 => format!("{}m", minutes.max(0)),
        60..1440 => format!("{}h {}m", minutes / 60, minutes % 60),
        _ => format!("{}d {}h", minutes / 1440, minutes / 60 % 24),
    }
}

/// Quando zera: "18:19" se for hoje, senão "2 nov".
pub fn fmt_when(at: DateTime<Local>, now: DateTime<Local>) -> String {
    if at.date_naive() == now.date_naive() {
        at.format("%H:%M").to_string()
    } else {
        format!("{} {}", at.day(), MONTHS_PT[at.month0() as usize])
    }
}

/// "834", "12.3k", "1.2M", "3.4B".
pub fn fmt_tokens(n: u64) -> String {
    let (value, unit) = match n {
        0..1_000 => return n.to_string(),
        1_000..1_000_000 => (n as f64 / 1e3, "k"),
        1_000_000..1_000_000_000 => (n as f64 / 1e6, "M"),
        _ => (n as f64 / 1e9, "B"),
    };
    let text = if value < 100.0 {
        format!("{value:.1}")
    } else {
        format!("{value:.0}")
    };
    format!("{}{unit}", text.trim_end_matches(".0"))
}

/// "agora", "há 5 min", "há 2 h", "há 3 dias".
pub fn fmt_ago(elapsed: TimeDelta) -> String {
    let minutes = elapsed.num_minutes().max(0);
    match minutes {
        0 => "agora".to_owned(),
        1..60 => format!("há {minutes} min"),
        60..1440 => format!("há {} h", minutes / 60),
        1440..2880 => "há 1 dia".to_owned(),
        _ => format!("há {} dias", minutes / 1440),
    }
}

/// Tempo de trabalho do mascote: "10s", "1m 9s", "1h 2m".
pub fn fmt_elapsed(elapsed: Duration) -> String {
    let secs = elapsed.as_secs();
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 {
        format!("{h}h {m}m")
    } else if m > 0 {
        format!("{m}m {s}s")
    } else {
        format!("{s}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_tokens_and_elapsed_time() {
        assert_eq!(fmt_tokens(834), "834");
        assert_eq!(fmt_tokens(12_345), "12.3k");
        assert_eq!(fmt_tokens(5_000), "5k");
        assert_eq!(fmt_tokens(250_400), "250k");
        assert_eq!(fmt_tokens(1_234_567), "1.2M");
        assert_eq!(fmt_tokens(3_400_000_000), "3.4B");
        assert_eq!(fmt_elapsed(Duration::from_secs(10)), "10s");
        assert_eq!(fmt_elapsed(Duration::from_secs(69)), "1m 9s");
        assert_eq!(fmt_elapsed(Duration::from_secs(3720)), "1h 2m");
        assert_eq!(fmt_ago(TimeDelta::minutes(1500)), "há 1 dia");
        assert_eq!(fmt_ago(TimeDelta::minutes(3000)), "há 2 dias");
    }

    #[test]
    fn names_the_tool_in_use() {
        let line = r#"{"message":{"content":[{"type":"tool_use","id":"t1","name":"Grep","input":{"pattern":"\"name\":\"x\""}}]},"type":"assistant"}"#;
        assert_eq!(tool_name(line), Some("Grep"));
        assert_eq!(Tool::from_name("Grep"), Tool::Search);
        assert_eq!(Tool::from_name("Edit"), Tool::Write);
        assert_eq!(Tool::from_name("mcp__figma__x"), Tool::Web);
        assert_eq!(Tool::from_name("Agent"), Tool::Team);
        assert_eq!(Tool::from_name("Bash"), Tool::Build);
        assert_eq!(tool_name(r#"{"type":"text","name":"x"}"#), None);
    }

    #[test]
    fn parses_usage_limits() {
        let text = "You are currently using your subscription to power your Claude Code usage\n\
            \n\
            Current session: 68% used · resets Oct 28, 6:19pm (America/Sao_Paulo)\n\
            Current week (all models): 100% used · resets Nov 2, 1:59pm (America/Sao_Paulo)\n\
            \n\
            Last 24h · 692 requests · 9 sessions\n\
              87%  Start fresh when you switch tasks · run /clear\n";
        let now = Local.with_ymd_and_hms(2026, 10, 28, 16, 0, 0).unwrap();
        let limits = parse_limits(text, now).unwrap();
        let session = limits.session.as_ref().unwrap();
        let week = limits.week.as_ref().unwrap();
        assert_eq!(session.percent, 68);
        assert_eq!(
            session.resets,
            Some(Local.with_ymd_and_hms(2026, 10, 28, 18, 19, 0).unwrap())
        );
        assert_eq!(week.percent, 100);
        assert!(week.is_current(now));
        assert_eq!(fmt_left(session.left(now).unwrap()), "2h 19m");
        assert_eq!(fmt_left(week.left(now).unwrap()), "4d 21h");
        assert_eq!(fmt_when(session.resets.unwrap(), now), "18:19");
        assert_eq!(fmt_when(week.resets.unwrap(), now), "2 nov");
        assert_eq!(
            parse_reset("Nov 2, 2pm", now),
            Some(Local.with_ymd_and_hms(2026, 11, 2, 14, 0, 0).unwrap())
        );
        assert_eq!(
            parse_reset("12:05am", now),
            Some(Local.with_ymd_and_hms(2026, 10, 29, 0, 5, 0).unwrap())
        );
        // Janeiro visto em dezembro é do ano seguinte.
        let december = Local.with_ymd_and_hms(2026, 12, 30, 10, 0, 0).unwrap();
        assert_eq!(
            parse_reset("Jan 2, 1:00pm", december),
            Some(Local.with_ymd_and_hms(2027, 1, 2, 13, 0, 0).unwrap())
        );
        assert!(parse_limits("Last 24h · 3 requests", now).is_none());
    }

    #[test]
    fn auth_status_reports_logout() {
        assert!(logged_out(r#"{ "loggedIn": false, "authMethod": "none" }"#));
        assert!(!logged_out(
            r#"{ "loggedIn": true, "authMethod": "claude.ai" }"#
        ));
        assert!(!logged_out("não é JSON"));
    }

    #[test]
    fn only_expired_end_marks_are_deleted() {
        let dir = std::env::temp_dir().join(format!("ilha-ends-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let old = SystemTime::now() - ENDED_KEEP - Duration::from_secs(60);
        let mark = |name: &str, at: Option<SystemTime>| {
            let path = dir.join(name);
            let file = File::create(&path).unwrap();
            if let Some(at) = at {
                file.set_modified(at).unwrap();
            }
            path
        };
        let expired = mark("a.ended", Some(old));
        let recent = mark("b.ended", None);
        let waiting = mark("c.waiting", Some(old));
        forget_old_ends(&dir);
        assert!(!expired.exists());
        assert!(recent.exists() && waiting.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn finds_a_claude_cmd_on_the_path() {
        let dir = std::env::temp_dir().join(format!("ilha-path-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cmd = dir.join("claude.cmd");
        std::fs::write(&cmd, "@echo off").unwrap();
        let empty = std::env::temp_dir().join("ilha-path-test-vazia");
        assert_eq!(find_claude([empty, dir.clone()].into_iter()), Some(cmd));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_line_cut_anywhere_continues_in_the_next_read() {
        let log = "ação\n{}\n".as_bytes();
        for cut in 0..=log.len() {
            let (mut line, mut offset, mut lines) = (Vec::new(), 0, Vec::new());
            for mut part in [&log[..cut], &log[cut..]] {
                while next_line(&mut part, &mut line, &mut offset) {
                    lines.push(line.clone());
                }
            }
            assert_eq!(lines.concat(), log, "corte em {cut}");
            assert_eq!((lines.len(), offset), (2, log.len() as u64));
            assert!(line.is_empty());
        }
    }

    #[test]
    fn deleted_log_is_forgotten() {
        let dir = std::env::temp_dir().join(format!("ilha-forget-test-{}", std::process::id()));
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

    #[test]
    fn reads_appended_lines_and_dedupes_repeated_messages() {
        let dir = std::env::temp_dir().join(format!("ilha-claude-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let now = chrono::Utc::now().to_rfc3339();
        let line = |id: &str, out: u64| {
            format!(
                r#"{{"type":"assistant","timestamp":"{now}","requestId":"r-{id}","cwd":"C:\\Users\\x\\meu-projeto","message":{{"id":"{id}","usage":{{"input_tokens":10,"output_tokens":{out},"cache_creation_input_tokens":100,"cache_read_input_tokens":1000}}}}}}"#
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
        assert_eq!(stats.doing, Doing::Thinking);

        // Pediu uma ferramenta: está trabalhando.
        let tool = line("c", 1).replace(
            r#""message":{"#,
            r#""message":{"content":[{"type":"tool_use","name":"Bash"}],"#,
        );
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        std::io::Write::write_all(&mut file, tool.as_bytes()).unwrap();
        tracker.read_new(&path);
        assert_eq!(tracker.stats().doing, Doing::Tool(Tool::Build));

        // Comando longo: nada escrito há 30 s, mas o turno segue aberto.
        for state in tracker.files.values_mut() {
            state.live_write = Some(Instant::now() - Duration::from_secs(30));
        }
        assert!(tracker.stats().active);

        // Ferramenta falhou: susto, ainda trabalhando.
        let fail = r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"Exit code 1","is_error":true}]},"toolUseResult":"Error"}"#.to_owned() + "\n";
        std::io::Write::write_all(&mut file, fail.as_bytes()).unwrap();
        tracker.read_new(&path);
        let stats = tracker.stats();
        assert!(stats.oops && stats.active);

        // Fim do turno: parado na hora, comemorando.
        let end =
            r#"{"type":"system","subtype":"turn_duration","durationMs":1000}"#.to_owned() + "\n";
        std::io::Write::write_all(&mut file, end.as_bytes()).unwrap();
        tracker.read_new(&path);
        let stats = tracker.stats();
        assert!(!stats.active);
        assert!(stats.celebrating);

        // Novo pedido; a cópia do pedido à API (com uma interrupção antiga no
        // histórico) não fecha o turno.
        let ask = r#"{"type":"user","message":{"content":"de novo"}}"#.to_owned() + "\n";
        let blob = r#"{"type":"api-request-blob","messages":[{"content":[{"type":"text","text":"[Request interrupted by user]"}]}]}"#.to_owned() + "\n";
        std::io::Write::write_all(&mut file, (ask + &blob).as_bytes()).unwrap();
        tracker.read_new(&path);
        assert!(tracker.stats().active);

        // Comando local (ex.: `/compact`) não abre turno.
        let compact = r#"{"type":"user","message":{"role":"user","content":"<command-name>/compact</command-name>"}}"#.to_owned()
            + "\n"
            + r#"{"type":"user","message":{"role":"user","content":"<local-command-stdout>Compacted</local-command-stdout>"}}"#
            + "\n";
        let mut quiet = Tracker::default();
        let other = dir.join("local.jsonl");
        std::fs::write(&other, compact).unwrap();
        quiet.read_new(&other);
        assert!(!quiet.stats().active);

        // Você interrompeu uma ferramenta: a recusa grava um erro antes, mas
        // é susto, não "ops".
        let refused = r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"The user doesn't want to proceed","is_error":true}]},"toolUseResult":"Error"}"#.to_owned() + "\n";
        std::io::Write::write_all(&mut file, refused.as_bytes()).unwrap();

        // Você interrompeu: parado, sentado de susto.
        let stop = r#"{"type":"user","message":{"content":[{"type":"text","text":"[Request interrupted by user]"}]}}"#.to_owned() + "\n";
        std::io::Write::write_all(&mut file, stop.as_bytes()).unwrap();
        tracker.read_new(&path);
        let stats = tracker.stats();
        assert!(!stats.active && stats.startled && !stats.oops);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn tracks_each_session_apart() {
        let dir = std::env::temp_dir().join(format!("ilha-sessions-test-{}", std::process::id()));
        let sub = dir.join("aaa").join("subagents");
        std::fs::create_dir_all(&sub).unwrap();
        let ask = |cwd: &str| {
            format!(r#"{{"type":"user","cwd":"{cwd}","message":{{"content":"oi"}}}}"#) + "\n"
        };
        let a = dir.join("aaa.jsonl");
        let b = dir.join("bbb.jsonl");
        std::fs::write(&a, ask(r"C:\\x\\alfa")).unwrap();
        std::fs::write(&b, ask(r"C:\\x\\beta")).unwrap();
        // Subagente conta para a sessão que o chamou.
        let helper = sub.join("agent-1.jsonl");
        std::fs::write(&helper, ask(r"C:\\x\\alfa")).unwrap();
        assert_eq!(session_id(&helper), "aaa");

        let mut tracker = Tracker::default();
        for path in [&a, &b, &helper] {
            tracker.read_new(path);
        }
        let stats = tracker.stats();
        let names: Vec<_> = stats.sessions.iter().map(|s| s.project.as_str()).collect();
        assert_eq!(names, ["alfa", "beta"]);
        assert!(stats.sessions.iter().all(|s| s.active));

        // Só a sessão "beta" termina: só ela comemora.
        let end =
            r#"{"type":"system","subtype":"turn_duration","durationMs":1000}"#.to_owned() + "\n";
        std::fs::write(&b, ask(r"C:\\x\\beta") + &end).unwrap();
        tracker.read_new(&b);
        let stats = tracker.stats();
        let beta = stats.sessions.iter().find(|s| s.project == "beta").unwrap();
        let alfa = stats.sessions.iter().find(|s| s.project == "alfa").unwrap();
        assert!(beta.celebrating && !beta.active);
        assert!(alfa.active && !alfa.celebrating);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn restart_mid_turn_stays_active() {
        let dir = std::env::temp_dir().join(format!("ilha-restart-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ask =
            r#"{"type":"user","cwd":"C:\\x\\alfa","message":{"content":"oi"}}"#.to_owned() + "\n";
        let end =
            r#"{"type":"system","subtype":"turn_duration","durationMs":1000}"#.to_owned() + "\n";
        std::fs::write(dir.join("aberto.jsonl"), &ask).unwrap();
        std::fs::write(dir.join("fechado.jsonl"), ask + &end).unwrap();

        let stats = Tracker::scan(&dir).stats();
        let names: Vec<_> = stats.sessions.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(names, ["aberto"]);
        assert!(stats.active && !stats.celebrating);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_turn_counts_from_its_prompt_until_it_ends() {
        let dir = std::env::temp_dir().join(format!("ilha-since-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let lines = [
            r#"{"type":"user","timestamp":"2026-10-30T10:00:00Z","message":{"role":"user","content":"oi"}}"#,
            r#"{"type":"user","timestamp":"2026-10-30T10:05:00Z","toolUseResult":{},"message":{"role":"user","content":"x"}}"#,
        ];
        std::fs::write(&path, lines.join("\n") + "\n").unwrap();
        let mut tracker = Tracker::default();
        tracker.read_new(&path);
        let start = DateTime::parse_from_rfc3339("2026-10-30T10:00:00Z").unwrap();
        let usage = |output, at: &str| Message {
            day: Local::now().date_naive(),
            at: DateTime::parse_from_rfc3339(at).unwrap().into(),
            session: "s".to_owned(),
            usage: Usage {
                output,
                ..Usage::default()
            },
        };
        tracker
            .messages
            .insert("antes".to_owned(), usage(5, "2026-10-30T09:59:00Z"));
        tracker
            .messages
            .insert("depois".to_owned(), usage(7, "2026-10-30T10:01:00Z"));
        assert_eq!(tracker.turn_output("s", start.into()), 7);
        let state = tracker.files.get(&path).unwrap();
        assert_eq!(state.turn_started, Some(start.into()));

        let mut text = std::fs::read_to_string(&path).unwrap();
        text += "{\"type\":\"system\",\"subtype\":\"turn_duration\"}\n";
        text += "{\"type\":\"user\",\"timestamp\":\"2026-10-30T11:00:00Z\",\"message\":{\"role\":\"user\",\"content\":\"de novo\"}}\n";
        std::fs::write(&path, text).unwrap();
        tracker.read_new(&path);
        let next = DateTime::parse_from_rfc3339("2026-10-30T11:00:00Z").unwrap();
        let state = tracker.files.get(&path).unwrap();
        assert_eq!(state.turn_started, Some(next.into()));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn compaction_closes_the_turn_it_opened() {
        let dir = std::env::temp_dir().join(format!("ilha-compact-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let lines = [
            r#"{"type":"user","message":{"role":"user","content":"/compact"}}"#,
            r#"{"type":"system","subtype":"compact_boundary"}"#,
            r#"{"type":"user","isCompactSummary":true,"message":{"role":"user","content":"This session is being continued"}}"#,
            r#"{"type":"user","isMeta":true,"message":{"role":"user","content":"<local-command-caveat>x"}}"#,
        ];
        std::fs::write(&path, lines.join("\n") + "\n").unwrap();
        let mut tracker = Tracker::default();
        tracker.read_new(&path);
        let stats = tracker.stats();
        assert!(!stats.active && !stats.celebrating);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn wakes_at_the_nearest_deadline() {
        let mut tracker = Tracker::default();
        // Outra sessão com turno aberto (prazo longe) e uma comemorando.
        tracker.files.insert(
            PathBuf::from("a.jsonl"),
            FileState {
                turn_open: true,
                live_write: Some(Instant::now()),
                ..Default::default()
            },
        );
        tracker.pulses.insert(
            "b".to_owned(),
            Pulse {
                turn_ended: Some(Instant::now()),
                ..Default::default()
            },
        );
        let wake = tracker.idle_at().unwrap();
        assert!(wake <= Instant::now() + CELEBRATE);
    }

    #[test]
    fn ended_session_says_goodbye_and_stops() {
        let dir = std::env::temp_dir().join(format!("ilha-ended-test-{}", std::process::id()));
        let marks = dir.join("marcas");
        std::fs::create_dir_all(&marks).unwrap();
        let path = dir.join("fim.jsonl");
        std::fs::write(
            &path,
            r#"{"type":"user","message":{"content":"oi"}}"#.to_owned() + "\n",
        )
        .unwrap();
        let mut tracker = Tracker {
            waiting_dir: Some(marks.clone()),
            ..Default::default()
        };
        tracker.read_new(&path);
        assert!(tracker.stats().active);

        // Sessão sem log (ex.: `claude -p` em segundo plano): não se despede.
        std::fs::write(marks.join("fantasma.ended"), "other").unwrap();
        assert!(tracker.stats().leaving.is_none());

        // `/exit` no meio do turno: o hook marca, nada fecha o turno no log.
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(marks.join("fim.ended"), "").unwrap();
        let stats = tracker.stats();
        assert!(!stats.active);
        assert!(stats.leaving.is_some());
        assert!(stats.sessions[0].ended.is_some());

        assert!(!stats.cleared);
        std::fs::write(marks.join("fim.ended"), "clear").unwrap();
        assert!(tracker.stats().cleared);

        // As linhas que o Claude Code grava logo depois do hook não contam.
        tracker.read_new(&path);
        assert!(tracker.stats().leaving.is_some());

        // Retomada: escreveu bem depois da marca, vale de novo.
        let back = std::fs::File::options()
            .write(true)
            .open(marks.join("fim.ended"))
            .unwrap();
        back.set_modified(SystemTime::now() - ENDING_GRACE * 2)
            .unwrap();
        std::fs::write(
            &path,
            r#"{"type":"user","message":{"content":"oi"}}"#.to_owned()
                + "\n"
                + r#"{"type":"user","message":{"content":"de novo"}}"#
                + "\n",
        )
        .unwrap();
        tracker.read_new(&path);
        let stats = tracker.stats();
        assert!(stats.active && stats.leaving.is_none());

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn session_tokens_include_subagents() {
        let dir = std::env::temp_dir().join(format!("ilha-subtokens-test-{}", std::process::id()));
        let sub = dir.join("sss").join("subagents");
        std::fs::create_dir_all(&sub).unwrap();
        let now = chrono::Utc::now().to_rfc3339();
        let reply = |id: &str, out: u64| {
            format!(
                r#"{{"type":"assistant","timestamp":"{now}","cwd":"C:\\x\\proj","message":{{"id":"{id}","usage":{{"output_tokens":{out}}}}}}}"#
            ) + "\n"
        };
        let main = dir.join("sss.jsonl");
        let helper = sub.join("agent-1.jsonl");
        std::fs::write(&main, reply("a", 5)).unwrap();
        std::fs::write(&helper, reply("b", 7)).unwrap();

        let mut tracker = Tracker::default();
        tracker.read_new(&main);
        tracker.read_new(&helper);
        // O subagente escreveu por último, mas o card mostra a sessão toda.
        let session = tracker.stats().session.unwrap();
        assert_eq!(session.usage.output, 12);
        assert_eq!(session.project, "proj");

        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn desktop_origin_survives_startup_and_changes_when_resumed_in_cli() {
        let dir = std::env::temp_dir().join(format!("ilha-claude-desktop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("desktop.jsonl");
        let now = Local::now().to_rfc3339();
        let line = format!(
            "{{\"type\":\"user\",\"entrypoint\":\"claude-desktop\",\"cwd\":\"C:\\\\Projetos\\\\project\",\"timestamp\":\"{now}\"}}\n"
        );
        std::fs::write(&path, line).unwrap();
        let mut tracker = Tracker::scan(&dir);
        assert!(tracker.stats().sessions[0].desktop);
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        std::io::Write::write_all(&mut file, b"{\"type\":\"user\",\"entrypoint\":\"cli\"}\n")
            .unwrap();
        tracker.read_new(&path);
        assert!(!tracker.stats().sessions[0].desktop);
        let marks = dir.join("marks");
        std::fs::create_dir(&marks).unwrap();
        std::fs::write(marks.join("desktop.desktop"), "").unwrap();
        tracker.waiting_dir = Some(marks);
        assert!(tracker.stats().sessions[0].desktop);
        assert!(desktop_entrypoint("local-agent"));
        assert!(!desktop_entrypoint("sdk-cli"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn desktop_title_and_scratch_project() {
        assert_eq!(
            project_name(
                r"C:\Users\u\AppData\Local\Claude-Data\claude-x\scratch-workspaces\a\b\scratch-2026-11-13-0dec21"
            ),
            "Desktop"
        );
        assert_eq!(project_name(r"C:\Projetos\ilha"), "ilha");
        let dir = std::env::temp_dir().join(format!("ilha-claude-title-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let lines = [
            r#"{"type":"custom-title","customTitle":"Minha conversa"}"#,
            r#"{"type":"ai-title","aiTitle":"Gerado depois"}"#,
        ];
        std::fs::write(&path, lines.join("\n") + "\n").unwrap();
        let tracker = Tracker::scan(&dir);
        assert_eq!(
            tracker.files[&path].title.as_deref(),
            Some("Minha conversa")
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn clear_then_exit_is_one_pet() {
        let dir = std::env::temp_dir().join(format!("ilha-claude-chain-{}", std::process::id()));
        let proj = dir.join("proj");
        let marks = dir.join("marks");
        std::fs::create_dir_all(&proj).unwrap();
        std::fs::create_dir_all(&marks).unwrap();
        let old = (Local::now() - chrono::Duration::minutes(5)).to_rfc3339();
        let now = Local::now().to_rfc3339();
        let line = |ts: &str| {
            format!("{{\"type\":\"user\",\"cwd\":\"C:\\\\x\\\\proj\",\"timestamp\":\"{ts}\"}}\n")
        };
        std::fs::write(proj.join("a.jsonl"), line(&old)).unwrap();
        std::fs::write(proj.join("b.jsonl"), line(&now)).unwrap();
        // Outra pasta: não é continuação.
        std::fs::create_dir_all(dir.join("other")).unwrap();
        std::fs::write(dir.join("other/c.jsonl"), line(&now)).unwrap();
        std::fs::write(marks.join("a.ended"), "clear").unwrap();
        std::fs::write(marks.join("b.ended"), "prompt_input_exit").unwrap();
        std::fs::write(marks.join("c.ended"), "other").unwrap();
        let tracker = Tracker::scan_with(&dir, Some(marks));
        let sessions = tracker.stats().sessions;
        let ids: Vec<(&str, Option<&str>)> = sessions
            .iter()
            .map(|s| (s.id.as_str(), s.follows.as_deref()))
            .collect();
        assert_eq!(ids, vec![("b", Some("a")), ("c", None)]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn clear_continues_in_one_session_only() {
        let dir = std::env::temp_dir().join(format!("ilha-claude-two-{}", std::process::id()));
        let proj = dir.join("proj");
        let marks = dir.join("marks");
        std::fs::create_dir_all(&proj).unwrap();
        std::fs::create_dir_all(&marks).unwrap();
        let at = |secs: i64| (Local::now() + chrono::Duration::seconds(secs)).to_rfc3339();
        let line = |ts: &str| {
            format!("{{\"type\":\"user\",\"cwd\":\"C:\\\\x\\\\proj\",\"timestamp\":\"{ts}\"}}\n")
        };
        std::fs::write(proj.join("a.jsonl"), line(&at(-300))).unwrap();
        // "b" é o `/clear` de "a" (começou junto); "c" é outro terminal que
        // abriu segundos depois na mesma pasta.
        std::fs::write(proj.join("b.jsonl"), line(&at(0))).unwrap();
        std::fs::write(proj.join("c.jsonl"), line(&at(4))).unwrap();
        std::fs::write(marks.join("a.ended"), "clear").unwrap();
        std::fs::write(marks.join("b.ended"), "other").unwrap();
        std::fs::write(marks.join("c.ended"), "other").unwrap();
        let tracker = Tracker::scan_with(&dir, Some(marks));
        let ids: Vec<(String, Option<String>)> = tracker
            .stats()
            .sessions
            .into_iter()
            .map(|s| (s.id, s.follows))
            .collect();
        assert_eq!(
            ids,
            vec![
                ("b".to_owned(), Some("a".to_owned())),
                ("c".to_owned(), None)
            ]
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn denied_request_clears_waiting_mark() {
        let dir = std::env::temp_dir().join(format!("ilha-claude-deny-{}", std::process::id()));
        let marks = dir.join("marks");
        std::fs::create_dir_all(&marks).unwrap();
        let path = dir.join("s.jsonl");
        std::fs::write(&path, "").unwrap();
        let mut tracker = Tracker::scan(&dir);
        tracker.waiting_dir = Some(marks.clone());
        std::fs::write(marks.join("s.waiting"), "").unwrap();
        // Interrupção antiga (antes da marca) não apaga.
        let old = r#"{"type":"user","timestamp":"2020-01-01T00:00:00Z","message":{"content":[{"type":"text","text":"[Request interrupted by user]"}]}}"#;
        std::fs::write(&path, format!("{old}\n")).unwrap();
        tracker.read_new(&path);
        assert!(marks.join("s.waiting").exists());
        let now = Local::now().to_rfc3339();
        let deny = format!(
            r#"{{"type":"user","timestamp":"{now}","message":{{"content":[{{"type":"text","text":"[Request interrupted by user for tool use]"}}]}}}}"#
        );
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        std::io::Write::write_all(&mut file, format!("{deny}\n").as_bytes()).unwrap();
        tracker.read_new(&path);
        assert!(!marks.join("s.waiting").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn desktop_turn_ends_on_stop_hook_summary() {
        let dir = std::env::temp_dir().join(format!("ilha-claude-stop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let ask = r#"{"type":"user","entrypoint":"claude-desktop","message":{"content":"oi"}}"#;
        std::fs::write(&path, format!("{ask}\n")).unwrap();
        let mut tracker = Tracker::scan(&dir);
        tracker.read_new(&path);
        for state in tracker.files.values_mut() {
            state.live_write = Some(Instant::now());
        }
        assert!(tracker.stats().active);
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        // Hook de Stop mandou continuar: o turno segue.
        let blocked =
            r#"{"type":"system","subtype":"stop_hook_summary","preventedContinuation":true}"#;
        std::io::Write::write_all(&mut file, format!("{blocked}\n").as_bytes()).unwrap();
        tracker.read_new(&path);
        assert!(tracker.stats().active);
        let stop =
            r#"{"type":"system","subtype":"stop_hook_summary","preventedContinuation":false}"#;
        std::io::Write::write_all(&mut file, format!("{stop}\n").as_bytes()).unwrap();
        tracker.read_new(&path);
        let stats = tracker.stats();
        assert!(!stats.active && stats.celebrating);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod state_regressions {
    use super::*;
    #[test]
    fn active_session_supplies_both_pose_and_metadata() {
        let active = PathBuf::from("/audit/active.jsonl");
        let idle = PathBuf::from("/audit/idle.jsonl");
        let mut tracker = Tracker::default();
        tracker.files.insert(
            active.clone(),
            FileState {
                project: Some("working-project".to_owned()),
                turn_open: true,
                live_write: Some(Instant::now()),
                ..Default::default()
            },
        );
        tracker.files.insert(
            idle.clone(),
            FileState {
                project: Some("idle-project".to_owned()),
                ..Default::default()
            },
        );
        tracker.pulses.insert(
            session_id(&active),
            Pulse {
                doing: Doing::Tool(Tool::Build),
                ..Default::default()
            },
        );
        tracker.pulses.insert(session_id(&idle), Pulse::default());
        tracker.current = Some(idle);
        let stats = tracker.stats();
        assert_eq!(stats.sessions.len(), 1);
        assert!(stats.active);
        assert_eq!(stats.doing, Doing::Tool(Tool::Build));
        assert_eq!(stats.session.unwrap().project, "working-project");
        tracker.files.get_mut(&active).unwrap().turn_open = false;
        let stats = tracker.stats();
        assert!(!stats.active);
        assert_eq!(stats.session.unwrap().project, "idle-project");
    }
    #[test]
    fn expired_windows_do_not_keep_pet_exhausted_or_tired() {
        let now = Local::now();
        let mut window = Window {
            percent: 100,
            resets: Some(now - TimeDelta::seconds(1)),
            span: SESSION_SPAN,
        };
        let limits = Limits {
            session: Some(window.clone()),
            week: None,
        };
        assert!(!limits.exhausted());
        assert!(!limits.nearly_out());
        assert!(!window.is_current(window.resets.unwrap()));
        window.resets = Some(now + TimeDelta::hours(1));
        let limits = Limits {
            session: Some(window.clone()),
            week: None,
        };
        assert!(limits.exhausted());
        window.percent = 95;
        let limits = Limits {
            session: Some(window.clone()),
            week: None,
        };
        assert!(limits.nearly_out());
        window.resets = None;
        assert!(window.is_current(now));
    }
}
