//! Compromissos marcados no calendário da ilha. Só locais: ficam em
//! `~/.local/share/ilha/agenda.json`, sem sincronizar com nada (a ilha não
//! acessa a rede).

use std::path::{Path, PathBuf};

use chrono::{NaiveDate, NaiveDateTime, NaiveTime, TimeDelta, Timelike};
use serde::{Deserialize, Serialize};

const STORE: &str = ".local/share/ilha/agenda.json";
/// Quanto antes do horário vem o primeiro lembrete.
pub const HEADS_UP: TimeDelta = TimeDelta::minutes(10);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub date: NaiveDate,
    /// Sem hora: o dia todo (sem lembrete).
    pub time: Option<NaiveTime>,
    pub title: String,
    /// Minutos de antecedência do primeiro lembrete; sem valor, `HEADS_UP`.
    /// 0 desliga o aviso antecipado. Opcional no JSON: agendas antigas seguem válidas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead: Option<u16>,
}

impl Entry {
    fn at(&self) -> Option<NaiveDateTime> {
        self.time.map(|t| self.date.and_time(t))
    }

    #[cfg(windows)]
    fn at_and_lead(&self) -> Option<(NaiveDateTime, TimeDelta)> {
        Some((self.at()?, self.heads_up()))
    }

    /// Antecedência do lembrete "em N min"; zero quando desligado.
    pub fn heads_up(&self) -> TimeDelta {
        self.lead
            .map_or(HEADS_UP, |minutes| TimeDelta::minutes(i64::from(minutes)))
    }
}

/// Lembrete que deu a hora.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reminder {
    /// Faltam `HEADS_UP` para começar.
    Soon(String),
    /// Começa agora.
    Now(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Agenda {
    /// Em ordem (dia, hora); os sem hora vêm antes no dia.
    entries: Vec<Entry>,
}

impl Agenda {
    #[cfg(windows)]
    pub fn load_from(path: &Path) -> std::io::Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(err) => return Err(err),
        };
        let entries = serde_json::from_str(&text)
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
        let mut agenda = Self { entries };
        agenda.sort();
        Ok(agenda)
    }

    #[cfg(windows)]
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        use std::io::Write;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_vec_pretty(&self.entries).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(&text)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(tmp, path)
    }

    pub fn load() -> Self {
        let entries: Vec<Entry> = store()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|text| {
                serde_json::from_str(&text)
                    .inspect_err(|err| tracing::warn!(%err, "agenda.json inválido"))
                    .ok()
            })
            .unwrap_or_default();
        let mut agenda = Agenda { entries };
        agenda.sort();
        agenda
    }

    pub fn save(&self) {
        let Some(path) = store() else {
            return;
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let text = match serde_json::to_string_pretty(&self.entries) {
            Ok(text) => text,
            Err(err) => {
                tracing::warn!(%err, "não consegui montar a agenda");
                return;
            }
        };
        // Escreve num temporário e renomeia: uma queda no meio não apaga a
        // agenda inteira.
        let tmp = path.with_extension("json.tmp");
        if let Err(err) = std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, &path)) {
            tracing::warn!(%err, "não consegui salvar a agenda");
        }
    }

    fn sort(&mut self) {
        self.entries.sort_by_key(|e| (e.date, e.time));
    }

    pub fn add(&mut self, entry: Entry) {
        self.entries.push(entry);
        self.sort();
    }

    pub fn remove(&mut self, entry: &Entry) {
        if let Some(i) = self.entries.iter().position(|e| e == entry) {
            self.entries.remove(i);
        }
    }

    pub fn on(&self, day: NaiveDate) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(move |e| e.date == day)
    }

    pub fn has(&self, day: NaiveDate) -> bool {
        self.on(day).next().is_some()
    }

    /// Próximo compromisso de hoje em diante: com hora, só os que ainda não
    /// começaram; sem hora, os de hoje contam o dia inteiro.
    pub fn next(&self, now: NaiveDateTime) -> Option<&Entry> {
        self.entries.iter().find(|e| match e.at() {
            Some(at) => at >= now,
            None => e.date >= now.date(),
        })
    }

    /// Lembretes cujo instante caiu em (`since`, `now`]. Se os dois caem no
    /// mesmo intervalo (marcado para daqui a pouco), vale só o "agora".
    pub fn due(&self, since: NaiveDateTime, now: NaiveDateTime) -> Vec<Reminder> {
        self.hits(since, now)
            .map(|(e, now)| {
                if now {
                    Reminder::Now(e.title.clone())
                } else {
                    Reminder::Soon(e.title.clone())
                }
            })
            .collect()
    }

    /// Como `due`, com o compromisso inteiro (para saber a antecedência).
    /// `true` = começa agora.
    #[cfg(windows)]
    pub fn due_entries(&self, since: NaiveDateTime, now: NaiveDateTime) -> Vec<(&Entry, bool)> {
        self.hits(since, now).collect()
    }

    fn hits(
        &self,
        since: NaiveDateTime,
        now: NaiveDateTime,
    ) -> impl Iterator<Item = (&Entry, bool)> {
        let hit = move |t: NaiveDateTime| since < t && t <= now;
        self.entries.iter().filter_map(move |e| {
            let at = e.at()?;
            let lead = e.heads_up();
            if hit(at) {
                Some((e, true))
            } else if lead > TimeDelta::zero() && hit(at - lead) {
                Some((e, false))
            } else {
                None
            }
        })
    }

    /// Próximo instante depois de `after` em que algum lembrete dispara: a
    /// ilha agenda o tique para ele em vez de conferir a cada minuto.
    #[cfg(windows)]
    pub fn next_alert(&self, after: NaiveDateTime) -> Option<NaiveDateTime> {
        self.entries
            .iter()
            .filter_map(Entry::at_and_lead)
            .flat_map(|(at, lead)| [Some(at), (lead > TimeDelta::zero()).then(|| at - lead)])
            .flatten()
            .filter(|t| *t > after)
            .min()
    }
}

/// Hora digitada: "15", "15h", "15h30", "15:30", "9.5"? não; "0930" sim.
/// Vazio = sem hora (`Some(None)`); inválido = `None`.
pub fn parse_time(text: &str) -> Option<Option<NaiveTime>> {
    let t = text.trim().to_lowercase();
    if t.is_empty() {
        return Some(None);
    }
    let (h, m) = if let Some((h, m)) = t.split_once([':', 'h']) {
        (h, if m.is_empty() { "0" } else { m })
    } else if t.len() > 2 && t.chars().all(|c| c.is_ascii_digit()) {
        t.split_at(t.len() - 2)
    } else {
        (t.as_str(), "0")
    };
    let h: u32 = h.trim().parse().ok()?;
    let m: u32 = m.trim().parse().ok()?;
    NaiveTime::from_hms_opt(h, m, 0).map(Some)
}

/// "15h", "15h30".
pub fn fmt_time(t: NaiveTime) -> String {
    match t.minute() {
        0 => format!("{}h", t.hour()),
        m => format!("{}h{m:02}", t.hour()),
    }
}

fn store() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| Path::new(&h).join(STORE))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, day).unwrap()
    }

    fn hm(h: u32, m: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(h, m, 0).unwrap()
    }

    fn entry(day: u32, time: Option<NaiveTime>, title: &str) -> Entry {
        Entry {
            date: d(day),
            time,
            title: title.to_owned(),
            lead: None,
        }
    }

    #[test]
    fn parses_typed_times() {
        assert_eq!(parse_time(""), Some(None));
        assert_eq!(parse_time(" 15 "), Some(Some(hm(15, 0))));
        assert_eq!(parse_time("15h"), Some(Some(hm(15, 0))));
        assert_eq!(parse_time("15H30"), Some(Some(hm(15, 30))));
        assert_eq!(parse_time("9:05"), Some(Some(hm(9, 5))));
        assert_eq!(parse_time("0930"), Some(Some(hm(9, 30))));
        assert_eq!(parse_time("25h"), None);
        assert_eq!(parse_time("15:61"), None);
        assert_eq!(parse_time("amanhã"), None);
    }

    #[test]
    fn formats_times() {
        assert_eq!(fmt_time(hm(15, 0)), "15h");
        assert_eq!(fmt_time(hm(9, 5)), "9h05");
    }

    #[test]
    fn keeps_entries_in_order() {
        let mut a = Agenda::default();
        a.add(entry(4, Some(hm(15, 0)), "dentista"));
        a.add(entry(4, None, "aniversário"));
        a.add(entry(3, Some(hm(9, 0)), "reunião"));
        let titles: Vec<_> = a.entries.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles, ["reunião", "aniversário", "dentista"]);
        assert!(a.has(d(4)) && !a.has(d(5)));
        a.remove(&entry(4, None, "aniversário"));
        assert_eq!(a.on(d(4)).count(), 1);
    }

    #[test]
    fn next_skips_what_already_started() {
        let mut a = Agenda::default();
        a.add(entry(3, Some(hm(9, 0)), "reunião"));
        a.add(entry(3, None, "feriado"));
        a.add(entry(4, Some(hm(15, 0)), "dentista"));
        let at = |h, m| d(3).and_time(hm(h, m));
        assert_eq!(a.next(at(8, 0)).unwrap().title, "feriado");
        a.remove(&entry(3, None, "feriado"));
        assert_eq!(a.next(at(8, 0)).unwrap().title, "reunião");
        assert_eq!(a.next(at(9, 1)).unwrap().title, "dentista");
    }

    #[test]
    fn reminds_ahead_and_on_time() {
        let mut a = Agenda::default();
        a.add(entry(3, Some(hm(15, 0)), "dentista"));
        a.add(entry(3, None, "feriado"));
        let at = |h, m| d(3).and_time(hm(h, m));
        assert!(a.due(at(14, 49), at(14, 49)).is_empty());
        assert_eq!(
            a.due(at(14, 49), at(14, 50)),
            [Reminder::Soon("dentista".into())]
        );
        assert!(a.due(at(14, 50), at(14, 59)).is_empty());
        assert_eq!(
            a.due(at(14, 59), at(15, 0)),
            [Reminder::Now("dentista".into())]
        );
        // Dormiu por cima dos dois: só o "agora".
        assert_eq!(
            a.due(at(14, 0), at(15, 5)),
            [Reminder::Now("dentista".into())]
        );
    }

    #[test]
    fn lead_moves_or_disables_the_early_reminder() {
        let mut a = Agenda::default();
        a.add(Entry {
            lead: Some(30),
            ..entry(3, Some(hm(15, 0)), "dentista")
        });
        a.add(Entry {
            lead: Some(0),
            ..entry(3, Some(hm(16, 0)), "reunião")
        });
        let at = |h, m| d(3).and_time(hm(h, m));
        assert_eq!(
            a.due(at(14, 29), at(14, 30)),
            [Reminder::Soon("dentista".into())]
        );
        assert!(
            a.due(at(14, 49), at(14, 50)).is_empty(),
            "não avisa nos 10 min"
        );
        assert!(
            a.due(at(15, 49), at(15, 50)).is_empty(),
            "lead 0: sem aviso antes"
        );
        assert_eq!(
            a.due(at(15, 59), at(16, 0)),
            [Reminder::Now("reunião".into())]
        );
    }
}
