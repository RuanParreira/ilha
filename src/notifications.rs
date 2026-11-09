//! Notificações do sistema, só observadas.
//!
//! Uma conexão D-Bus de sessão dedicada vira *monitor* (`BecomeMonitor`) e
//! recebe cópias das chamadas `org.freedesktop.Notifications.Notify`. O
//! servidor de notificações continua sendo o do COSMIC; a ilha não responde
//! nada e não consegue (nem tenta) invocar ações das notificações.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use cosmic::iced::widget::image;
use futures::channel::mpsc::Sender;
use futures::{SinkExt, StreamExt};
use zbus::fdo::MonitoringProxy;
use zbus::message::Type;
use zbus::zvariant::OwnedValue;
use zbus::{MatchRule, MessageStream};

const RESTART_DELAY: Duration = Duration::from_secs(5);
/// Arquivo do cosmic-config com o "Não perturbe" do COSMIC. Ausente = falso.
const DND_PATH: &str = ".config/cosmic/com.system76.CosmicNotifications/v1/do_not_disturb";
/// Lado máximo guardado para imagens embutidas (avatares podem vir enormes).
const MAX_IMAGE_SIDE: u32 = 96;

#[derive(Debug, Clone)]
pub struct Notification {
    pub summary: String,
    pub body: String,
    pub icon: Icon,
    /// Id do `.desktop` do app (dica `desktop-entry`), para abrir ao clicar.
    pub desktop_entry: Option<String>,
    /// Avisos do Claude: título da sessão, para focar o terminal dela ao
    /// clicar.
    pub session_title: Option<String>,
    pub session_desktop: Option<crate::agents::Provider>,
}

#[derive(Debug, Clone)]
pub enum Icon {
    /// Imagem embutida (`image-data`) ou arquivo de imagem.
    Image(image::Handle),
    /// Nome de ícone do tema.
    Named(String),
    /// Pet de uma sessão (avisos da própria ilha), com a cor dela (índice
    /// em `pets::tint`).
    Mascot(crate::mascot::Pose, crate::agents::Provider, usize),
    None,
}

/// Stream com cada notificação enviada no barramento de sessão.
pub fn watch() -> impl futures::Stream<Item = Notification> {
    cosmic::iced::stream::channel(16, |mut tx: Sender<Notification>| async move {
        loop {
            if let Err(err) = monitor(&mut tx).await {
                tracing::warn!(?err, "monitor de notificações caiu; reiniciando");
            }
            if tx.is_closed() {
                return;
            }
            tokio::time::sleep(RESTART_DELAY).await;
        }
    })
}

async fn monitor(tx: &mut Sender<Notification>) -> zbus::Result<()> {
    // Conexão própria: depois de virar monitor ela só recebe.
    let conn = zbus::Connection::session().await?;
    let rule = MatchRule::builder()
        .msg_type(Type::MethodCall)
        .interface("org.freedesktop.Notifications")?
        .member("Notify")?
        .build();
    MonitoringProxy::new(&conn)
        .await?
        .become_monitor(&[rule], 0)
        .await?;

    let mut messages = MessageStream::from(&conn);
    while let Some(msg) = messages.next().await {
        let msg = msg?;
        let header = msg.header();
        if header.message_type() != Type::MethodCall
            || header.member().is_none_or(|m| m.as_str() != "Notify")
        {
            continue;
        }
        let Ok(args) = msg.body().deserialize::<NotifyArgs>() else {
            continue;
        };
        if do_not_disturb() {
            continue;
        }
        // Decodificar imagens é trabalho de CPU; fora do executor async.
        let Ok(notification) = tokio::task::spawn_blocking(move || parse(args)).await else {
            continue;
        };
        if tx.send(notification).await.is_err() {
            break;
        }
    }
    Ok(())
}

/// `Notify(app_name, replaces_id, app_icon, summary, body, actions, hints, expire_timeout)`
type NotifyArgs = (
    String,
    u32,
    String,
    String,
    String,
    Vec<String>,
    HashMap<String, OwnedValue>,
    i32,
);

fn parse((_, _, app_icon, summary, body, _, hints, _): NotifyArgs) -> Notification {
    let desktop_entry = hint_string(&hints, &["desktop-entry"]);
    let icon = hint_image(&hints, &["image-data", "image_data", "icon_data"])
        .or_else(|| {
            let path = hint_string(&hints, &["image-path", "image_path"])?;
            image_from_location(&path)
        })
        .or_else(|| image_from_location(&app_icon))
        .unwrap_or_else(|| {
            if !app_icon.is_empty() && !app_icon.contains('/') {
                Icon::Named(app_icon)
            } else if let Some(entry) = &desktop_entry {
                Icon::Named(entry.clone())
            } else {
                Icon::None
            }
        });

    Notification {
        summary: strip_markup(&summary),
        // Uma linha só cabe na ilha.
        body: strip_markup(&body)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
        icon,
        desktop_entry,
        session_title: None,
        session_desktop: None,
    }
}

pub fn do_not_disturb() -> bool {
    let Some(home) = std::env::var_os("HOME") else {
        return false;
    };
    std::fs::read_to_string(Path::new(&home).join(DND_PATH)).is_ok_and(|s| s.trim() == "true")
}

fn hint_string(hints: &HashMap<String, OwnedValue>, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| {
        let v = hints.get(*k)?.try_clone().ok()?;
        String::try_from(v).ok().filter(|s| !s.is_empty())
    })
}

/// `image-data` é `(iiibiiay)`: largura, altura, bytes por linha, tem alfa,
/// bits por canal, canais, pixels.
fn hint_image(hints: &HashMap<String, OwnedValue>, keys: &[&str]) -> Option<Icon> {
    keys.iter().find_map(|k| {
        let v = hints.get(*k)?.try_clone().ok()?;
        let (w, h, stride, _alpha, bits, channels, data) =
            <(i32, i32, i32, bool, i32, i32, Vec<u8>)>::try_from(v).ok()?;
        if bits != 8 || !(channels == 3 || channels == 4) || w <= 0 || h <= 0 {
            return None;
        }
        let (w, h, stride, channels) = (w as usize, h as usize, stride as usize, channels as usize);
        let mut rgba = Vec::with_capacity(w * h * 4);
        for row in 0..h {
            let line = data.get(row * stride..row * stride + w * channels)?;
            for px in line.chunks_exact(channels) {
                rgba.extend_from_slice(&px[..3]);
                rgba.push(if channels == 4 { px[3] } else { u8::MAX });
            }
        }
        let img = ::image::RgbaImage::from_raw(w as u32, h as u32, rgba)?;
        Some(Icon::Image(small_handle(
            ::image::DynamicImage::ImageRgba8(img),
        )))
    })
}

/// Caminho absoluto ou `file://` para uma imagem.
fn image_from_location(location: &str) -> Option<Icon> {
    let path = location.strip_prefix("file://").unwrap_or(location);
    if !path.starts_with('/') {
        return None;
    }
    let img = ::image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    Some(Icon::Image(small_handle(img)))
}

fn small_handle(img: ::image::DynamicImage) -> image::Handle {
    let img = if img.width().max(img.height()) > MAX_IMAGE_SIDE {
        img.thumbnail(MAX_IMAGE_SIDE, MAX_IMAGE_SIDE)
    } else {
        img
    };
    let rgba = img.into_rgba8();
    image::Handle::from_rgba(rgba.width(), rgba.height(), rgba.into_raw())
}

/// O corpo pode ter um subconjunto de HTML (`<b>`, `<a href>`...).
fn strip_markup(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}
