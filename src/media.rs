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
/// Espera antes de ler de volta o volume, para o player aplicar.
const VOLUME_CHECK_DELAY: Duration = Duration::from_millis(150);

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

    /// 0.0–1.0. Alguns players (Chrome) aceitam a escrita e a ignoram.
    #[zbus(property)]
    fn volume(&self) -> zbus::Result<f64>;
    #[zbus(property)]
    fn set_volume(&self, value: f64) -> zbus::Result<()>;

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
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// Capa do álbum, só quando é arquivo local (`file://`). URLs `http(s)`
    /// são ignoradas: a ilha não acessa a rede.
    pub art: Option<PathBuf>,
    pub length: Option<Duration>,
    /// `mpris:trackid`, exigido pelo `SetPosition`; só com `can_seek`.
    pub seek_id: Option<String>,
    /// Processo dono do player no D-Bus, para achar o áudio dele no mixer.
    pub pid: Option<u32>,
}

#[derive(Debug, Clone, Copy)]
pub enum Command {
    PlayPause,
    Next,
    Previous,
}

/// Stream que emite o player ativo sempre que ele muda.
///
/// Reavalia só quando um player emite `PropertiesChanged` ou aparece/some do
/// barramento; um poll lento cobre players que não emitem sinais.
pub fn watch() -> impl futures::Stream<Item = Option<Media>> {
    cosmic::iced::stream::channel(8, |mut tx: Sender<Option<Media>>| async move {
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

        let mut last: Option<Media> = None;
        loop {
            let current = active_player(&conn).await.unwrap_or_else(|err| {
                tracing::debug!(?err, "falha ao ler MPRIS");
                None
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

/// Volume do próprio player, 0–100.
pub async fn volume(bus_name: String) -> Option<u8> {
    let conn = Connection::session().await.ok()?;
    let player = player_proxy(&conn, &bus_name).await.ok()?;
    let v = player.volume().await.ok()?;
    Some((v * 100.0).round().clamp(0.0, 100.0) as u8)
}

/// Muda o volume do próprio player, sem conferir.
pub async fn set_volume(bus_name: String, percent: u8) {
    let result = async {
        let conn = Connection::session().await?;
        let player = player_proxy(&conn, &bus_name).await?;
        player.set_volume(f64::from(percent) / 100.0).await
    }
    .await;
    if let Err(err) = result {
        tracing::debug!(?err, %bus_name, "volume do player indisponível");
    }
}

/// Muda o volume do player e lê de volta para saber se ele obedeceu (o
/// Chrome aceita a escrita sem erro e a ignora). `None` = não dá para saber:
/// o valor pedido já era o atual.
pub async fn probe_volume(bus_name: String, percent: u8) -> Option<bool> {
    let result = async {
        let conn = Connection::session().await?;
        let player = player_proxy(&conn, &bus_name).await?;
        let wanted = f64::from(percent) / 100.0;
        let before = player.volume().await?;
        if (before - wanted).abs() < 0.02 {
            return Ok(None);
        }
        player.set_volume(wanted).await?;
        tokio::time::sleep(VOLUME_CHECK_DELAY).await;
        Ok::<_, zbus::Error>(Some((player.volume().await? - wanted).abs() < 0.02))
    }
    .await;
    result.unwrap_or_else(|err| {
        tracing::debug!(?err, %bus_name, "volume do player indisponível");
        Some(false)
    })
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

/// Escolhe o player tocando; senão, o primeiro pausado.
async fn active_player(conn: &Connection) -> zbus::Result<Option<Media>> {
    let dbus = DBusProxy::new(conn).await?;
    let mut paused = None;

    for name in dbus.list_names().await? {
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
        let media = Media {
            bus_name: name.to_owned(),
            title: string_field(&metadata, "xesam:title").unwrap_or_default(),
            artist: artist_field(&metadata).unwrap_or_default(),
            playing: status == "Playing",
            art: art_field(&metadata),
            length: length_field(&metadata),
            pid: match zbus::names::BusName::try_from(name) {
                Ok(bus) => dbus.get_connection_unix_process_id(bus).await.ok(),
                Err(_) => None,
            },
            seek_id: if player.can_seek().await.unwrap_or(false) {
                track_id_field(&metadata)
            } else {
                None
            },
        };

        if media.playing {
            return Ok(Some(media));
        }
        paused.get_or_insert(media);
    }

    Ok(paused)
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
