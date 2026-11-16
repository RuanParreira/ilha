//! Players de mídia via MPRIS (D-Bus de sessão).

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use futures::channel::mpsc::Sender;
use futures::stream::BoxStream;
use futures::{FutureExt, SinkExt, StreamExt};
use zbus::fdo::DBusProxy;
use zbus::proxy::CacheProperties;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue};
use zbus::{Connection, MatchRule, MessageStream};

const MPRIS_PREFIX: &str = "org.mpris.MediaPlayer2.";
/// O playerctld só espelha outro player; mostrá-lo duplicaria o real.
const IGNORED_PLAYERS: &[&str] = &["org.mpris.MediaPlayer2.playerctld"];
const DEBOUNCE: Duration = Duration::from_millis(60);
const FALLBACK_POLL: Duration = Duration::from_secs(10);

#[zbus::proxy(
    interface = "org.mpris.MediaPlayer2",
    default_path = "/org/mpris/MediaPlayer2"
)]
trait Root {
    /// Nome do player para mostrar, ex. "Spotify".
    #[zbus(property)]
    fn identity(&self) -> zbus::Result<String>;
}

#[zbus::proxy(
    interface = "org.mpris.MediaPlayer2.Player",
    default_path = "/org/mpris/MediaPlayer2"
)]
trait Player {
    fn play_pause(&self) -> zbus::Result<()>;
    fn next(&self) -> zbus::Result<()>;
    fn previous(&self) -> zbus::Result<()>;
    /// Pula para `position` (µs) se `track_id` ainda for a faixa atual.
    fn set_position(&self, track_id: &ObjectPath<'_>, position: i64) -> zbus::Result<()>;

    #[zbus(property)]
    fn can_seek(&self) -> zbus::Result<bool>;

    #[zbus(property)]
    fn playback_status(&self) -> zbus::Result<String>;

    #[zbus(property)]
    fn metadata(&self) -> zbus::Result<HashMap<String, OwnedValue>>;

    /// Microssegundos. Não emite `PropertiesChanged`; precisa ser consultado.
    #[zbus(property)]
    fn position(&self) -> zbus::Result<i64>;
}

#[derive(Debug, Clone, PartialEq)]
pub struct Media {
    /// Nome no barramento, ex. `org.mpris.MediaPlayer2.spotify`.
    pub bus_name: String,
    /// Nome do player para mostrar, ex. "Spotify".
    pub identity: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    /// Capa do álbum, só quando é arquivo local (`file://`). URLs `http(s)`
    /// são ignoradas: a ilha não acessa a rede.
    pub art: Option<PathBuf>,
    pub length: Option<Duration>,
    /// `mpris:trackid`, exigido pelo `SetPosition`; só com `can_seek`.
    pub seek_id: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub enum Command {
    PlayPause,
    Next,
    Previous,
}

/// Stream que emite os players (exceto os parados) sempre que algo muda.
///
/// Reavalia só quando um player emite `PropertiesChanged` ou aparece/some do
/// barramento; um poll lento cobre players que não emitem sinais.
pub fn watch() -> impl futures::Stream<Item = Vec<Media>> {
    cosmic::iced::stream::channel(8, |mut tx: Sender<Vec<Media>>| async move {
        let conn = match Connection::session().await {
            Ok(c) => c,
            Err(err) => {
                tracing::error!(?err, "sem D-Bus de sessão; mídia desativada");
                return;
            }
        };

        let mut signals = signals(&conn).await.unwrap_or_else(|err| {
            tracing::warn!(?err, "sem sinais MPRIS; usando só poll");
            futures::stream::pending().boxed()
        });

        let mut last = Vec::new();
        loop {
            let current = players(&conn).await.unwrap_or_else(|err| {
                tracing::debug!(?err, "falha ao ler MPRIS");
                Vec::new()
            });
            if current != last {
                if tx.send(current.clone()).await.is_err() {
                    return;
                }
                last = current;
            }

            tokio::select! {
                Some(()) = signals.next() => {
                    // Players costumam mandar vários sinais seguidos.
                    tokio::time::sleep(DEBOUNCE).await;
                    while let Some(Some(())) = signals.next().now_or_never() {}
                }
                () = tokio::time::sleep(FALLBACK_POLL) => {}
            }
        }
    })
}

async fn signals(conn: &Connection) -> zbus::Result<BoxStream<'static, ()>> {
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.DBus.Properties")?
        .member("PropertiesChanged")?
        .path("/org/mpris/MediaPlayer2")?
        .build();
    let props = MessageStream::for_match_rule(rule, conn, None).await?;

    let owners = DBusProxy::new(conn)
        .await?
        .receive_name_owner_changed()
        .await?
        .filter(|signal| {
            let is_mpris = signal
                .args()
                .is_ok_and(|args| args.name().starts_with(MPRIS_PREFIX));
            futures::future::ready(is_mpris)
        });

    Ok(futures::stream::select(props.map(|_| ()), owners.map(|_| ())).boxed())
}

pub async fn send(bus_name: String, cmd: Command) {
    let result = async {
        let conn = Connection::session().await?;
        let player = player_proxy(&conn, &bus_name).await?;
        match cmd {
            Command::PlayPause => player.play_pause().await,
            Command::Next => player.next().await,
            Command::Previous => player.previous().await,
        }
    }
    .await;

    if let Err(err) = result {
        tracing::warn!(?err, %bus_name, ?cmd, "comando MPRIS falhou");
    }
}

/// Pula a faixa `track_id` para `position`.
pub async fn seek(bus_name: String, track_id: String, position: Duration) {
    let result = async {
        let conn = Connection::session().await?;
        let player = player_proxy(&conn, &bus_name).await?;
        let track = ObjectPath::try_from(track_id.as_str())?;
        let micros = i64::try_from(position.as_micros()).unwrap_or(i64::MAX);
        player.set_position(&track, micros).await
    }
    .await;
    if let Err(err) = result {
        tracing::warn!(?err, %bus_name, "SetPosition falhou");
    }
}

/// Posição atual da faixa, ou `None` se o player não informar.
pub async fn position(bus_name: String) -> Option<Duration> {
    let conn = Connection::session().await.ok()?;
    let player = player_proxy(&conn, &bus_name).await.ok()?;
    let micros = player.position().await.ok()?;
    u64::try_from(micros).ok().map(Duration::from_micros)
}

async fn player_proxy<'a>(conn: &Connection, bus_name: &'a str) -> zbus::Result<PlayerProxy<'a>> {
    PlayerProxy::builder(conn)
        .destination(bus_name)?
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

/// O player a mostrar: o escolhido, se ainda existir; senão, o primeiro
/// tocando; senão, o primeiro pausado.
pub fn pick<'a>(players: &'a [Media], pinned: Option<&str>) -> Option<&'a Media> {
    players
        .iter()
        .find(|m| Some(m.bus_name.as_str()) == pinned)
        .or_else(|| players.iter().find(|m| m.playing))
        .or_else(|| players.first())
}

/// Durante a tolerância, um player antigo pausado não substitui a última faixa.
pub fn during_linger(current: Option<Media>, previous: Option<&Media>) -> Option<Media> {
    current
        .filter(|media| {
            media.playing
                || previous.is_none_or(|old| {
                    media.bus_name == old.bus_name
                        && media.title == old.title
                        && media.artist == old.artist
                        && media.album == old.album
                        && media.seek_id == old.seek_id
                })
        })
        .or_else(|| {
            previous.map(|old| Media {
                playing: false,
                ..old.clone()
            })
        })
}

/// Algum player além de `pinned` começou a tocar agora? Aí a escolha cai: o
/// que acabou de começar é o que interessa. Lista antiga vazia (partida,
/// leitura que falhou) não diz quem começou.
pub fn other_started(old: &[Media], new: &[Media], pinned: &str) -> bool {
    !old.is_empty()
        && new.iter().any(|m| {
            m.playing
                && m.bus_name != pinned
                && !old.iter().any(|o| o.bus_name == m.bus_name && o.playing)
        })
}

/// O player seguinte da lista, dando a volta.
pub fn next_player<'a>(players: &'a [Media], current: &str) -> Option<&'a Media> {
    let at = players.iter().position(|m| m.bus_name == current)?;
    players.get((at + 1) % players.len())
}

/// Em ordem de nome no barramento: a ordem de `ListNames` muda.
async fn players(conn: &Connection) -> zbus::Result<Vec<Media>> {
    let dbus = DBusProxy::new(conn).await?;
    let mut names = dbus.list_names().await?;
    names.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    let mut players = Vec::new();

    for name in &names {
        let name = name.as_str();
        if !name.starts_with(MPRIS_PREFIX) || IGNORED_PLAYERS.contains(&name) {
            continue;
        }
        let Ok(player) = player_proxy(conn, name).await else {
            continue;
        };
        let Ok(status) = player.playback_status().await else {
            continue;
        };
        if status == "Stopped" {
            continue;
        }

        let metadata = player.metadata().await.unwrap_or_default();
        let identity = match RootProxy::builder(conn).destination(name)?.build().await {
            Ok(root) => root.identity().await.ok(),
            Err(_) => None,
        };
        players.push(Media {
            identity: identity
                .filter(|i| !i.is_empty())
                .unwrap_or_else(|| name.trim_start_matches(MPRIS_PREFIX).to_owned()),
            bus_name: name.to_owned(),
            title: string_field(&metadata, "xesam:title").unwrap_or_default(),
            artist: artist_field(&metadata).unwrap_or_default(),
            album: string_field(&metadata, "xesam:album").unwrap_or_default(),
            playing: status == "Playing",
            art: art_field(&metadata),
            length: length_field(&metadata),
            seek_id: if player.can_seek().await.unwrap_or(false) {
                track_id_field(&metadata)
            } else {
                None
            },
        });
    }

    Ok(players)
}

fn string_field(metadata: &HashMap<String, OwnedValue>, key: &str) -> Option<String> {
    let value = metadata.get(key)?.try_clone().ok()?;
    String::try_from(value).ok().filter(|s| !s.is_empty())
}

fn artist_field(metadata: &HashMap<String, OwnedValue>) -> Option<String> {
    let value = metadata.get("xesam:artist")?.try_clone().ok()?;
    let artists = Vec::<String>::try_from(value).ok()?;
    Some(artists.join(", ")).filter(|s| !s.is_empty())
}

fn track_id_field(metadata: &HashMap<String, OwnedValue>) -> Option<String> {
    let value = metadata.get("mpris:trackid")?.try_clone().ok()?;
    // Normalmente um object path; alguns players mandam string.
    OwnedObjectPath::try_from(value.try_clone().ok()?)
        .map(|p| p.to_string())
        .ok()
        .or_else(|| String::try_from(value).ok())
        .filter(|id| id.starts_with('/'))
}

fn art_field(metadata: &HashMap<String, OwnedValue>) -> Option<PathBuf> {
    let url = string_field(metadata, "mpris:artUrl")?;
    let path = PathBuf::from(percent_decode(url.strip_prefix("file://")?));
    path.is_file().then_some(path)
}

/// `mpris:length` em microssegundos; players usam `x` (i64) ou `t` (u64).
fn length_field(metadata: &HashMap<String, OwnedValue>) -> Option<Duration> {
    let value = metadata.get("mpris:length")?;
    let micros = i64::try_from(value.try_clone().ok()?)
        .ok()
        .and_then(|v| u64::try_from(v).ok())
        .or_else(|| u64::try_from(value.try_clone().ok()?).ok())?;
    (micros > 0).then(|| Duration::from_micros(micros))
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(byte) = s
                .get(i + 1..i + 3)
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(bus_name: &str, playing: bool) -> Media {
        Media {
            bus_name: bus_name.to_owned(),
            identity: bus_name.to_owned(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            playing,
            art: None,
            length: None,
            seek_id: None,
        }
    }

    fn picked(players: &[Media], pinned: Option<&str>) -> Option<String> {
        pick(players, pinned).map(|m| m.bus_name.clone())
    }

    #[test]
    fn picks_the_pinned_then_the_playing_then_the_first() {
        let list = [player("a", false), player("b", true), player("c", false)];
        assert_eq!(picked(&list, None).as_deref(), Some("b"));
        // A escolha vale mesmo com o player pausado.
        assert_eq!(picked(&list, Some("c")).as_deref(), Some("c"));
        // Player escolhido que sumiu não conta.
        assert_eq!(picked(&list, Some("x")).as_deref(), Some("b"));
        assert_eq!(picked(&list[..1], None).as_deref(), Some("a"));
        assert_eq!(picked(&[], None), None);
    }

    #[test]
    fn only_a_new_start_of_another_player_drops_the_choice() {
        let paused = [player("a", false), player("b", false)];
        let a_plays = [player("a", true), player("b", false)];
        let b_plays = [player("a", false), player("b", true)];
        assert!(other_started(&paused, &b_plays, "a"));
        assert!(!other_started(&paused, &a_plays, "a"));
        assert!(!other_started(&[], &b_plays, "a"));
        // Já tocava antes da escolha: continua valendo.
        assert!(!other_started(&b_plays, &b_plays, "a"));
    }

    #[test]
    fn next_player_wraps_around() {
        let list = [player("a", false), player("b", true)];
        assert_eq!(next_player(&list, "a").unwrap().bus_name, "b");
        assert_eq!(next_player(&list, "b").unwrap().bus_name, "a");
        assert!(next_player(&list, "x").is_none());
    }

    #[test]
    fn linger_does_not_restore_a_paused_video_after_another_audio_stops() {
        let mut audio = player("audio", true);
        audio.title = "Áudio novo".into();
        for bus_name in ["video", "audio"] {
            let mut old_video = player(bus_name, false);
            old_video.title = "Vídeo antigo".into();
            let shown = during_linger(Some(old_video), Some(&audio)).unwrap();
            assert_eq!(shown.bus_name, audio.bus_name);
            assert_eq!(shown.title, audio.title);
            assert!(!shown.playing);
        }
        assert_eq!(
            during_linger(None, Some(&audio)).unwrap().title,
            audio.title
        );
    }

    #[test]
    fn linger_keeps_same_track_updates_and_accepts_a_new_playing_track() {
        let mut previous = player("browser", true);
        previous.title = "Faixa".into();
        previous.seek_id = Some("/track/one".into());
        let mut paused = previous.clone();
        paused.playing = false;
        paused.art = Some(PathBuf::from("nova-capa.png"));
        assert_eq!(
            during_linger(Some(paused.clone()), Some(&previous)),
            Some(paused.clone())
        );

        paused.seek_id = Some("/track/two".into());
        assert_eq!(
            during_linger(Some(paused.clone()), Some(&previous))
                .unwrap()
                .seek_id,
            previous.seek_id
        );
        paused.playing = true;
        assert_eq!(
            during_linger(Some(paused.clone()), Some(&previous)),
            Some(paused.clone())
        );
        paused.playing = false;
        assert_eq!(during_linger(Some(paused.clone()), None), Some(paused));
        assert!(during_linger(None, None).is_none());
    }
}
