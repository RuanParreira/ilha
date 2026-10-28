//! Bateria via UPower (D-Bus de sistema).

use std::time::Duration;

use futures::channel::mpsc::Sender;
use futures::{SinkExt, StreamExt};
use zbus::proxy::CacheProperties;
use zbus::{Connection, MatchRule, MessageStream};

const DEVICE_PATH: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
/// Rede de segurança caso algum sinal se perca.
const FALLBACK_POLL: Duration = Duration::from_secs(60);

#[zbus::proxy(
    interface = "org.freedesktop.UPower.Device",
    default_service = "org.freedesktop.UPower",
    default_path = "/org/freedesktop/UPower/devices/DisplayDevice"
)]
trait Device {
    #[zbus(property)]
    fn is_present(&self) -> zbus::Result<bool>;

    #[zbus(property)]
    fn percentage(&self) -> zbus::Result<f64>;

    /// 1 carregando, 2 descarregando, 4 cheia, 5 aguardando carga.
    #[zbus(property)]
    fn state(&self) -> zbus::Result<u32>;
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
    pub full: bool,
}

/// Stream que emite o estado da bateria sempre que ele muda.
/// Não emite nada em máquinas sem bateria.
pub fn watch() -> impl futures::Stream<Item = Battery> {
    cosmic::iced::stream::channel(4, |mut tx: Sender<Battery>| async move {
        let setup = async {
            let conn = Connection::system().await?;
            let device = DeviceProxy::builder(&conn)
                .cache_properties(CacheProperties::No)
                .build()
                .await?;
            let rule = MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .interface("org.freedesktop.DBus.Properties")?
                .member("PropertiesChanged")?
                .path(DEVICE_PATH)?
                .build();
            let changes = MessageStream::for_match_rule(rule, &conn, None).await?;
            zbus::Result::Ok((device, changes))
        }
        .await;

        let (device, mut changes) = match setup {
            Ok(v) => v,
            Err(err) => {
                tracing::warn!(?err, "UPower indisponível; bateria desativada");
                return;
            }
        };

        if !device.is_present().await.unwrap_or(false) {
            tracing::info!("sem bateria");
            return;
        }

        let mut last = None;
        loop {
            if let (Ok(pct), Ok(state)) = (device.percentage().await, device.state().await) {
                let battery = Battery {
                    percent: pct.round().clamp(0.0, 100.0) as u8,
                    charging: matches!(state, 1 | 5),
                    full: state == 4,
                };
                if last != Some(battery) {
                    if tx.send(battery).await.is_err() {
                        return;
                    }
                    last = Some(battery);
                }
            }
            tokio::select! {
                Some(_) = changes.next() => {}
                () = tokio::time::sleep(FALLBACK_POLL) => {}
            }
        }
    })
}
