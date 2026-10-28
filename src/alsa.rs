//! Controles de hardware da placa de som (o mesmo que o `alsamixer`), via
//! `amixer`. Usado para corrigir desbalanço entre esquerdo e direito.

use std::process::Stdio;

use tokio::process::Command;

/// Um controle de volume de reprodução (`'PCM',0`, `'Master',0`...).
#[derive(Debug, Clone, PartialEq)]
pub struct Control {
    pub name: String,
    pub index: u32,
    /// Um valor (mono) ou dois (esquerdo, direito), em %.
    pub channels: Vec<u8>,
}

impl Control {
    pub fn label(&self) -> String {
        if self.index == 0 {
            self.name.clone()
        } else {
            format!("{} {}", self.name, self.index + 1)
        }
    }

    pub fn is_stereo(&self) -> bool {
        self.channels.len() == 2
    }

    pub fn balanced(&self) -> bool {
        self.channels.windows(2).all(|w| w[0] == w[1])
    }
}

/// Controles de reprodução da placa `card`.
pub async fn read(card: u32) -> Vec<Control> {
    let output = Command::new("amixer")
        .args(["-c", &card.to_string(), "scontents"])
        .env("LC_ALL", "C.UTF-8")
        .stderr(Stdio::null())
        .output()
        .await;
    match output {
        Ok(o) => parse(&String::from_utf8_lossy(&o.stdout)),
        Err(err) => {
            tracing::warn!(?err, "amixer indisponível");
            Vec::new()
        }
    }
}

/// Ajusta um controle: um valor para mono, dois (E, D) para estéreo.
pub fn set(card: u32, control: &Control, channels: &[u8]) {
    let values = channels
        .iter()
        .map(|v| format!("{v}%"))
        .collect::<Vec<_>>()
        .join(",");
    let mut cmd = std::process::Command::new("amixer");
    cmd.args([
        "-c",
        &card.to_string(),
        "-q",
        "sset",
        &format!("'{}',{}", control.name, control.index),
        &values,
    ]);
    if let Err(err) = crate::spawn_detached(&mut cmd) {
        tracing::warn!(?err, "não consegui ajustar o controle");
    }
}

/// Lê a saída de `amixer scontents`, só controles com volume de reprodução.
fn parse(text: &str) -> Vec<Control> {
    text.split("Simple mixer control ")
        .skip(1)
        .filter_map(|block| {
            let mut lines = block.lines();
            // 'PCM',0
            let header = lines.next()?;
            let (name, index) = header.rsplit_once(',')?;
            let name = name.trim_matches('\'').to_owned();
            let index = index.trim().parse().ok()?;
            if !block.contains("pvolume") {
                return None;
            }
            let channels: Vec<u8> = block
                .lines()
                .filter(|l| {
                    let l = l.trim_start();
                    l.starts_with("Mono:")
                        || l.starts_with("Front Left:")
                        || l.starts_with("Front Right:")
                })
                .filter(|l| l.contains("Playback"))
                .filter_map(|l| {
                    let start = l.find('[')? + 1;
                    let end = start + l[start..].find("%]")?;
                    l[start..end].parse().ok()
                })
                .collect();
            (!channels.is_empty()).then_some(Control {
                name,
                index,
                channels,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FUXI: &str = "Simple mixer control 'PCM',0
  Capabilities: pvolume pswitch
  Playback channels: Front Left - Front Right
  Limits: Playback 0 - 100
  Mono:
  Front Left: Playback 52 [52%] [0.20dB] [on]
  Front Right: Playback 47 [47%] [-1.00dB] [on]
Simple mixer control 'PCM',1
  Capabilities: pvolume pvolume-joined pswitch pswitch-joined
  Playback channels: Mono
  Limits: Playback 0 - 100
  Mono: Playback 53 [53%] [0.20dB] [on]
Simple mixer control 'Mic',0
  Capabilities: cvolume cvolume-joined cswitch cswitch-joined
  Capture channels: Mono
  Limits: Capture 0 - 31
  Mono: Capture 31 [100%] [0.12dB] [on]
";

    #[test]
    fn parses_playback_controls_only() {
        let controls = parse(FUXI);
        assert_eq!(controls.len(), 2);
        assert_eq!(controls[0].label(), "PCM");
        assert_eq!(controls[0].channels, [52, 47]);
        assert!(controls[0].is_stereo() && !controls[0].balanced());
        assert_eq!(controls[1].label(), "PCM 2");
        assert_eq!(controls[1].channels, [53]);
        assert!(controls[1].balanced());
    }
}
