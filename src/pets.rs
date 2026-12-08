//! Pets das sessões: prioridade das poses, cor e posição de cada um na ilha.
//! Lógica pura (o desenho fica em `mascot.rs`, a tela em `app.rs`).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, TimeDelta, Timelike};
use cosmic::iced::Color;

use crate::agents::{AgentStats, Doing, LiveSession, Provider, Tool};
use crate::mascot::{Pose, body_color};

/// Parado há tanto tempo, o mascote fica de bobeira; depois, cochila.
const BORED_AFTER: TimeDelta = TimeDelta::minutes(30);
const NAPPING_AFTER: TimeDelta = TimeDelta::hours(2);

/// Pose do mascote pelo estado do agente (sem carinho nem debug): a
/// despedida passa na frente, depois o que está acontecendo, o limite
/// esgotado (dormindo) e, parado, há quanto tempo.
pub fn stats_pose(stats: &AgentStats, exhausted: bool, now: DateTime<Local>) -> Pose {
    if stats.leaving.is_some() {
        return if stats.cleared {
            Pose::Cleared
        } else {
            Pose::Leaving
        };
    }
    if let Some(pose) = Busy::of_stats(stats).pose() {
        return pose;
    }
    if exhausted {
        return Pose::Sleeping;
    }
    let quiet = stats.last_activity.map(|t| now - t);
    if quiet.is_some_and(|d| d >= NAPPING_AFTER) {
        Pose::Napping
    } else if quiet.is_some_and(|d| d >= BORED_AFTER) {
        Pose::Bored
    } else {
        Pose::Idle
    }
}

/// Pose de quem está no meio de um turno (conta para as bolinhas).
pub fn is_working(pose: Pose) -> bool {
    matches!(
        pose,
        Pose::Thinking | Pose::Working(_) | Pose::Waiting | Pose::Sweeping | Pose::Oops
    )
}

/// O que o mascote está fazendo, em palavras; `None` parado.
pub fn pose_label(pose: Pose) -> Option<&'static str> {
    Some(match pose {
        Pose::Thinking => "pensando",
        Pose::Working(Tool::Build) => "rodando comandos",
        Pose::Working(Tool::Write) => "editando",
        Pose::Working(Tool::Search) => "lendo o código",
        Pose::Working(Tool::Web) => "na internet",
        Pose::Working(Tool::Team) => "com ajudantes",
        Pose::Waiting => "esperando você",
        Pose::Sweeping => "compactando",
        Pose::Celebrating => "pronto!",
        Pose::Oops => "ops, deu erro",
        Pose::Startled => "interrompido",
        Pose::Petted => "oi!",
        Pose::Leaving => "tchau!",
        Pose::Cleared => "limpinho",
        Pose::Idle | Pose::Bored | Pose::Napping | Pose::Sleeping => return None,
    })
}

/// Horário da touquinha: das 22h às 6h.
pub fn is_night(now: DateTime<Local>) -> bool {
    !(6..22).contains(&now.hour())
}

/// Quantos pets cabem lado a lado.
pub const MAX_SLIMES: usize = 3;
/// Cores das sessões de cada agente, bem diferentes entre si e das do outro.
/// A primeira é a cor principal do agente.
const CLAUDE_TINTS: [Color; MAX_SLIMES] = [
    body_color(Provider::Claude),
    Color::from_rgb8(0x5b, 0xb8, 0xa3),
    Color::from_rgb8(0xd9, 0x77, 0x9f),
];
const CODEX_TINTS: [Color; MAX_SLIMES] = [
    body_color(Provider::Codex),
    Color::from_rgb8(0xb3, 0x83, 0xf2),
    Color::from_rgb8(0x4c, 0xc9, 0xe8),
];
/// Uma sessão que volta dentro deste tempo recupera a cor e o lugar dela.
const MEMORY: Duration = Duration::from_secs(10 * 60);

/// `i`-ésima cor da paleta de sessões do agente.
pub fn tint(provider: Provider, i: usize) -> Color {
    match provider {
        Provider::Claude => CLAUDE_TINTS[i % MAX_SLIMES],
        Provider::Codex => CODEX_TINTS[i % MAX_SLIMES],
    }
}

/// O que decide a pose de uma sessão ou do agente todo.
pub struct Busy {
    pub waiting: bool,
    pub compacting: bool,
    pub oops: bool,
    pub active: bool,
    pub doing: Doing,
    pub startled: bool,
    pub celebrating: bool,
}

impl Busy {
    pub fn of_session(s: &LiveSession) -> Self {
        Self {
            waiting: s.waiting,
            compacting: s.compacting,
            oops: s.oops,
            active: s.active,
            doing: s.doing,
            startled: s.startled,
            celebrating: s.celebrating,
        }
    }

    pub fn of_stats(s: &AgentStats) -> Self {
        Self {
            waiting: s.waiting,
            compacting: s.compacting,
            oops: s.oops,
            active: s.active,
            doing: s.doing,
            startled: s.startled,
            celebrating: s.celebrating,
        }
    }

    /// Pose de quem tem algo acontecendo, em ordem de prioridade: o pedido
    /// de aprovação passa na frente (é o que precisa de você). `None`:
    /// parado.
    pub fn pose(&self) -> Option<Pose> {
        Some(if self.waiting {
            Pose::Waiting
        } else if self.compacting {
            Pose::Sweeping
        } else if self.oops {
            Pose::Oops
        } else if self.active {
            match self.doing {
                Doing::Thinking => Pose::Thinking,
                Doing::Tool(tool) => Pose::Working(tool),
            }
        } else if self.startled {
            Pose::Startled
        } else if self.celebrating {
            Pose::Celebrating
        } else {
            return None;
        })
    }
}

/// Pose do pet de uma sessão; a despedida passa na frente de tudo.
pub fn session_pose(s: &LiveSession) -> Pose {
    match (s.ended, s.cleared) {
        (Some(_), true) => Pose::Cleared,
        (Some(_), false) => Pose::Leaving,
        _ => Busy::of_session(s).pose().unwrap_or(Pose::Idle),
    }
}

/// Identidade do pet: a primeira sessão da cadeia de `/clear` (o terminal).
pub fn key(s: &LiveSession) -> &str {
    s.follows.as_deref().unwrap_or(&s.id)
}

struct Seen {
    tint: usize,
    /// Ordem de chegada (posição na ilha).
    order: u64,
    /// Última vez na lista.
    at: Instant,
}

/// Cor e lugar de cada pet, estáveis enquanto a sessão existir.
#[derive(Default)]
pub struct Pets {
    seen: HashMap<String, Seen>,
    next: u64,
}

impl Pets {
    /// Atualiza com as chaves (`key`) das sessões de cada agente. Cada uma
    /// mantém a cor que tem; quem estava na lista por último escolhe
    /// primeiro, quem volta só recupera a cor antiga se ninguém a pegou, e a
    /// nova fica com a primeira livre. Sozinha no agente: cor principal, a
    /// mesma do pet único (senão trocaria de cor quando o outro agente
    /// aparecesse).
    pub fn update<'a>(&mut self, groups: impl IntoIterator<Item = Vec<&'a str>>, now: Instant) {
        for mut keys in groups {
            // A mesma chave duas vezes ganharia duas cores numa entrada só.
            keys.sort_unstable();
            keys.dedup();
            keys.sort_by_key(|k| std::cmp::Reverse(self.seen.get(*k).map(|s| s.at)));
            let lone = keys.len() == 1;
            let mut used: Vec<usize> = Vec::new();
            for key in keys {
                let old = self.seen.get(key);
                let tint = if lone {
                    0
                } else {
                    old.map(|s| s.tint)
                        .filter(|t| !used.contains(t))
                        .unwrap_or_else(|| (0..).find(|i| !used.contains(i)).unwrap_or_default())
                };
                used.push(tint);
                let order = old.map_or_else(
                    || {
                        self.next += 1;
                        self.next
                    },
                    |s| s.order,
                );
                self.seen.insert(
                    key.to_owned(),
                    Seen {
                        tint,
                        order,
                        at: now,
                    },
                );
            }
        }
        self.seen.retain(|_, s| now.duration_since(s.at) < MEMORY);
    }

    pub fn tint(&self, key: &str) -> Option<usize> {
        self.seen.get(key).map(|s| s.tint)
    }

    /// Ordem de chegada; desconhecida vai para o fim.
    pub fn order(&self, key: &str) -> u64 {
        self.seen.get(key).map_or(u64::MAX, |s| s.order)
    }
}

/// Os `max` primeiros, na ordem dada; quem espera aprovação e ficaria de
/// fora entra no lugar do último que não espera.
pub fn visible<T>(items: Vec<T>, max: usize, waiting: impl Fn(&T) -> bool) -> Vec<T> {
    if items.len() <= max {
        return items;
    }
    let mut shown: Vec<usize> = (0..max).collect();
    for i in max..items.len() {
        if waiting(&items[i])
            && let Some(pos) = shown.iter().rposition(|&j| !waiting(&items[j]))
        {
            shown.remove(pos);
            shown.push(i);
        }
    }
    shown.sort_unstable();
    items
        .into_iter()
        .enumerate()
        .filter(|(i, _)| shown.contains(i))
        .map(|(_, item)| item)
        .collect()
}

/// Evita cores repetidas do mesmo agente quando uma quarta sessão entra entre as visíveis.
pub fn visible_colors(appearances: &[(Provider, Color)]) -> Vec<Color> {
    let mut used = Vec::new();
    appearances
        .iter()
        .map(|&(provider, original)| {
            let color = if used.contains(&(provider, original)) {
                (0..MAX_SLIMES)
                    .map(|i| tint(provider, i))
                    .find(|color| !used.contains(&(provider, *color)))
                    .unwrap_or(original)
            } else {
                original
            };
            used.push((provider, color));
            color
        })
        .collect()
}

/// Cores das 3 bolinhas de "vários trabalhando", uma cor por sessão
/// (`provider`, esperando aprovação). Até 3 sessões, proporcional (Claude e
/// Codex: laranja, azul, laranja); com mais, cada cor aparece ao menos uma
/// vez. `None` com menos de 2 trabalhando: aí vale o tempo e os tokens.
pub fn dot_colors(working: &[(Provider, bool)], amber: Color) -> Option<[Color; 3]> {
    if working.len() < 2 {
        return None;
    }
    let mut colors: Vec<Color> = {
        let mut sorted = working.to_vec();
        sorted.sort_by_key(|(p, _)| *p == Provider::Codex);
        sorted
            .into_iter()
            .map(|(p, waiting)| if waiting { amber } else { body_color(p) })
            .collect()
    };
    if colors.len() > 3 {
        let mut unique: Vec<Color> = Vec::new();
        for c in colors {
            if !unique.contains(&c) {
                unique.push(c);
            }
        }
        colors = unique;
    }
    Some(std::array::from_fn(|i| colors[i % colors.len()]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pose_by_stats() {
        let now = Local::now();
        let quiet = |minutes| AgentStats {
            last_activity: Some(now - TimeDelta::minutes(minutes)),
            ..Default::default()
        };
        assert_eq!(stats_pose(&quiet(5), false, now), Pose::Idle);
        assert_eq!(stats_pose(&quiet(30), false, now), Pose::Bored);
        assert_eq!(stats_pose(&quiet(120), false, now), Pose::Napping);
        assert_eq!(stats_pose(&quiet(5), true, now), Pose::Sleeping);
        // Trabalhando vale mais que o limite esgotado.
        let busy = AgentStats {
            active: true,
            ..quiet(5)
        };
        assert_eq!(stats_pose(&busy, true, now), Pose::Thinking);
        // A despedida passa na frente de tudo.
        let leaving = AgentStats {
            leaving: Some(std::time::SystemTime::now()),
            cleared: true,
            ..busy
        };
        assert_eq!(stats_pose(&leaving, true, now), Pose::Cleared);
    }

    #[test]
    fn colors_and_places_stay_put() {
        let mut pets = Pets::default();
        let now = Instant::now();
        pets.update([vec!["a"], vec![]], now);
        assert_eq!(pets.tint("a"), Some(0));
        pets.update([vec!["a", "b"], vec![]], now);
        pets.update([vec!["b", "a", "c"], vec![]], now);
        assert_eq!(
            (pets.tint("a"), pets.tint("b"), pets.tint("c")),
            (Some(0), Some(1), Some(2))
        );
        assert!(pets.order("a") < pets.order("b") && pets.order("b") < pets.order("c"));
        // "a" sai: as outras não mudam; "d" pega a cor livre.
        pets.update([vec!["b", "c", "d"], vec![]], now);
        assert_eq!(
            (pets.tint("b"), pets.tint("c"), pets.tint("d")),
            (Some(1), Some(2), Some(0))
        );
        // Sozinha no agente: cor principal. A paleta é por agente.
        pets.update([vec!["c"], vec!["x", "y"]], now);
        assert_eq!(pets.tint("c"), Some(0));
        assert_eq!((pets.tint("x"), pets.tint("y")), (Some(0), Some(1)));
    }

    #[test]
    fn dots_mix_the_agents_at_work() {
        let amber = Color::from_rgb(1.0, 0.74, 0.22);
        let (c, x) = (body_color(Provider::Claude), body_color(Provider::Codex));
        let dots = |w: &[(Provider, bool)]| dot_colors(w, amber);
        assert_eq!(dots(&[(Provider::Claude, false)]), None);
        assert_eq!(
            dots(&[(Provider::Codex, false), (Provider::Claude, false)]),
            Some([c, x, c])
        );
        assert_eq!(
            dots(&[(Provider::Claude, false), (Provider::Claude, false)]),
            Some([c, c, c])
        );
        assert_eq!(
            dots(&[
                (Provider::Codex, false),
                (Provider::Codex, true),
                (Provider::Claude, false)
            ]),
            Some([c, x, amber])
        );
        // Mais de 3: todo agente aparece.
        let many = [(Provider::Claude, false); 4];
        let mut with_codex = many.to_vec();
        with_codex.push((Provider::Codex, false));
        assert_eq!(dots(&with_codex), Some([c, x, c]));
    }

    #[test]
    fn waiting_session_is_never_hidden() {
        let items = vec![(1, false), (2, false), (3, false), (4, true), (5, false)];
        let shown: Vec<i32> = visible(items, 3, |i| i.1).iter().map(|i| i.0).collect();
        assert_eq!(shown, vec![1, 2, 4]);
        let few = vec![(1, false), (2, true)];
        assert_eq!(visible(few, 3, |i| i.1).len(), 2);
    }

    #[test]
    fn one_priority_for_every_pet() {
        let s = LiveSession {
            waiting: true,
            active: true,
            ..Default::default()
        };
        assert_eq!(session_pose(&s), Pose::Waiting);
        let gone = LiveSession {
            ended: Some(std::time::SystemTime::now()),
            cleared: true,
            waiting: true,
            ..Default::default()
        };
        assert_eq!(session_pose(&gone), Pose::Cleared);
        assert_eq!(session_pose(&LiveSession::default()), Pose::Idle);
    }
    #[test]
    fn waiting_overflow_does_not_repeat_a_visible_color() {
        let mut pets = Pets::default();
        pets.update([vec!["a", "b", "c", "d"]], Instant::now());
        let shown = visible(vec!["a", "b", "c", "d"], 3, |id| *id == "d");
        assert_eq!(shown, vec!["a", "b", "d"]);
        let original: Vec<_> = shown
            .iter()
            .map(|id| {
                (
                    Provider::Claude,
                    tint(Provider::Claude, pets.tint(id).unwrap()),
                )
            })
            .collect();
        let colors = visible_colors(&original);
        assert_eq!(
            colors,
            vec![
                tint(Provider::Claude, 0),
                tint(Provider::Claude, 1),
                tint(Provider::Claude, 2)
            ]
        );
        assert_eq!(
            visible_colors(&[
                (Provider::Claude, colors[0]),
                (Provider::Codex, tint(Provider::Codex, 0))
            ]),
            vec![colors[0], tint(Provider::Codex, 0)]
        );
        // Nenhuma troca quando as cores já são diferentes.
        let unique: Vec<_> = (0..3)
            .map(|i| (Provider::Claude, tint(Provider::Claude, i)))
            .collect();
        assert_eq!(
            visible_colors(&unique),
            unique.iter().map(|p| p.1).collect::<Vec<_>>()
        );
    }
}
