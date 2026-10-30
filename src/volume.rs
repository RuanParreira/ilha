//! Volume da saída padrão via `pactl` (PipeWire-Pulse).
//!
//! Usa `pactl subscribe` para saber quando algo mudou e `pactl list sinks`
//! para ler o estado. Sem bibliotecas nativas (nada para instalar com sudo) e
//! sem polling. Saída em texto com `LC_ALL=C.UTF-8`: chaves em inglês e nomes
//! com acento intactos (o modo JSON do pactl rejeita caracteres não-ASCII).

use std::process::Stdio;
use std::time::Duration;

use futures::SinkExt;
use futures::channel::mpsc::Sender;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

const DEBOUNCE: Duration = Duration::from_millis(30);
const RESTART_DELAY: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, PartialEq)]
pub struct Volume {
    /// Nome interno da saída; muda quando a saída padrão muda.
    pub sink: String,
    pub description: String,
    /// Porta ativa da saída (`analog-output-headphones`...): fone no P2 do
    /// notebook troca a porta, não a saída.
    pub port: Option<String>,
    pub percent: u8,
    pub muted: bool,
    /// Todas as saídas disponíveis, para escolher outra.
    pub outputs: Vec<Output>,
    /// Apps tocando som agora, para o mixer.
    pub apps: Vec<AppStream>,
    /// Placa ALSA da saída (`alsa.card`), para os ajustes de hardware.
    pub alsa_card: Option<u32>,
    /// Microfones (entradas, sem os `.monitor` das saídas).
    pub inputs: Vec<Output>,
    /// Microfone padrão: nome, volume (%) e mudo.
    pub mic: Option<Mic>,
    /// Apps gravando agora (qualquer microfone), para o indicador de
    /// privacidade.
    pub recording: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mic {
    pub name: String,
    pub percent: u8,
    pub muted: bool,
}

/// Um app no mixer: seus fluxos de áudio somados.
#[derive(Debug, Clone, PartialEq)]
pub struct AppStream {
    pub name: String,
    /// Nome de ícone do tema (`application.icon_name`).
    pub icon: Option<String>,
    pub streams: Vec<u32>,
    pub percent: u8,
    pub muted: bool,
}

/// Um `sink-input` do `pactl list sink-inputs`.
#[derive(Debug, Clone, PartialEq)]
struct SinkInput {
    index: u32,
    app: String,
    binary: Option<String>,
    pid: Option<String>,
    icon: Option<String>,
    percent: u8,
    muted: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    pub name: String,
    pub description: String,
}

/// Stream que emite o volume da saída padrão sempre que ele muda.
/// O primeiro valor é o estado inicial.
pub fn watch() -> impl futures::Stream<Item = Volume> {
    cosmic::iced::stream::channel(8, |mut tx: Sender<Volume>| async move {
        let mut last = None;
        loop {
            if let Err(err) = follow(&mut tx, &mut last).await {
                tracing::warn!(?err, "pactl subscribe terminou; reiniciando");
            }
            if tx.is_closed() {
                return;
            }
            tokio::time::sleep(RESTART_DELAY).await;
        }
    })
}

async fn follow(tx: &mut Sender<Volume>, last: &mut Option<Volume>) -> std::io::Result<()> {
    let mut child = pactl()
        .arg("subscribe")
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let stdout = child.stdout.take().expect("stdout piped");
    let mut lines = BufReader::new(stdout).lines();

    // Estado inicial antes de esperar eventos.
    emit_if_changed(tx, last).await;

    while let Some(line) = lines.next_line().await? {
        // Volume/mute da saída: evento de sink; troca da saída padrão: de
        // server; apps abrindo/fechando som ou mudando volume: de sink-input;
        // apps gravando: de source-output.
        if !(line.contains("on sink #")
            || line.contains("on server")
            || line.contains("on sink-input #")
            || line.contains("on source #")
            || line.contains("on source-output #"))
        {
            continue;
        }
        tokio::time::sleep(DEBOUNCE).await;
        // Descarta o resto da rajada de eventos; uma leitura cobre todos.
        while let Ok(Ok(Some(_))) =
            tokio::time::timeout(Duration::from_millis(5), lines.next_line()).await
        {}
        emit_if_changed(tx, last).await;
        if tx.is_closed() {
            break;
        }
    }
    Ok(())
}

async fn emit_if_changed(tx: &mut Sender<Volume>, last: &mut Option<Volume>) {
    let current = read().await;
    if current.is_some() && current != *last {
        if let Some(v) = &current {
            let _ = tx.send(v.clone()).await;
        }
        *last = current;
    }
}

/// Muda o volume da saída padrão. Não espera o `pactl`; o novo valor volta
/// pelo `watch` como qualquer outra mudança.
pub fn set(percent: u8) {
    let mut cmd = std::process::Command::new("pactl");
    cmd.args(["set-sink-volume", "@DEFAULT_SINK@", &format!("{percent}%")]);
    if let Err(err) = crate::spawn_detached(&mut cmd) {
        tracing::warn!(?err, "não consegui mudar o volume");
    }
}

fn pactl() -> Command {
    let mut cmd = Command::new("pactl");
    cmd.env("LC_ALL", "C.UTF-8").stderr(Stdio::null());
    cmd
}

async fn read() -> Option<Volume> {
    let default = pactl().arg("get-default-sink").output().await.ok()?;
    let default = String::from_utf8_lossy(&default.stdout).trim().to_owned();
    let list = pactl().args(["list", "sinks"]).output().await.ok()?;
    let inputs = pactl().args(["list", "sink-inputs"]).output().await.ok()?;
    let mut volume = parse_sink(&String::from_utf8_lossy(&list.stdout), &default)?;
    volume.apps = group_apps(parse_sink_inputs(&String::from_utf8_lossy(&inputs.stdout)));

    let default_source = pactl().arg("get-default-source").output().await.ok()?;
    let default_source = String::from_utf8_lossy(&default_source.stdout)
        .trim()
        .to_owned();
    let sources = pactl().args(["list", "sources"]).output().await.ok()?;
    let (inputs, mic) = parse_sources(&String::from_utf8_lossy(&sources.stdout), &default_source);
    volume.inputs = inputs;
    volume.mic = mic;
    let recording = pactl()
        .args(["list", "source-outputs"])
        .output()
        .await
        .ok()?;
    let short = pactl()
        .args(["list", "short", "sources"])
        .output()
        .await
        .ok()?;
    volume.recording = parse_recording(
        &String::from_utf8_lossy(&recording.stdout),
        &String::from_utf8_lossy(&short.stdout),
    );
    Some(volume)
}

/// Extrai a saída `name` da listagem em texto de `pactl list sinks`.
fn parse_sink(listing: &str, name: &str) -> Option<Volume> {
    let block = listing
        .split("\nSink #")
        .find(|block| block.lines().any(|l| l.trim() == format!("Name: {name}")))?;

    let get = |key: &str| field(block, key);

    // "front-left: 65059 /  99% / -0.19 dB,   front-right: ..." → média dos canais.
    let percents: Vec<u32> = get("Volume:")?
        .split('/')
        .filter_map(|part| part.trim().strip_suffix('%')?.parse().ok())
        .collect();
    let percent = percents.iter().sum::<u32>() / percents.len().max(1) as u32;

    let outputs = listing
        .split("\nSink #")
        .filter_map(|block| {
            let name = field(block, "Name:")?;
            Some(Output {
                name: name.to_owned(),
                description: field(block, "Description:").unwrap_or(name).to_owned(),
            })
        })
        .collect();

    Some(Volume {
        sink: name.to_owned(),
        description: get("Description:").unwrap_or(name).to_owned(),
        port: get("Active Port:").map(str::to_owned),
        percent: percent.min(u32::from(u8::MAX)) as u8,
        muted: get("Mute:") == Some("yes"),
        outputs,
        apps: Vec::new(),
        inputs: Vec::new(),
        mic: None,
        recording: Vec::new(),
        alsa_card: block.lines().find_map(|l| {
            let (k, v) = l.trim().split_once(" = ")?;
            (k == "alsa.card").then(|| v.trim_matches('"').parse().ok())?
        }),
    })
}

/// Microfones de `pactl list sources` (sem os `.monitor`) e o padrão.
fn parse_sources(listing: &str, default: &str) -> (Vec<Output>, Option<Mic>) {
    let mut inputs = Vec::new();
    let mut mic = None;
    for block in listing.split("Source #").skip(1) {
        let Some(name) = field(block, "Name:") else {
            continue;
        };
        if name.ends_with(".monitor") {
            continue;
        }
        if name == default {
            mic = Some(Mic {
                name: name.to_owned(),
                percent: average(
                    field(block, "Volume:")
                        .into_iter()
                        .flat_map(|v| v.split('/'))
                        .filter_map(|p| p.trim().strip_suffix('%')?.parse::<u32>().ok()),
                ),
                muted: field(block, "Mute:") == Some("yes"),
            });
        }
        inputs.push(Output {
            name: name.to_owned(),
            description: field(block, "Description:").unwrap_or(name).to_owned(),
        });
    }
    (inputs, mic)
}

/// Troca o microfone padrão.
pub fn set_default_source(name: &str) {
    run_pactl(&["set-default-source", name]);
}

/// Volume do microfone padrão.
pub fn set_mic(percent: u8) {
    run_pactl(&[
        "set-source-volume",
        "@DEFAULT_SOURCE@",
        &format!("{percent}%"),
    ]);
}

pub fn toggle_mic_mute() {
    run_pactl(&["set-source-mute", "@DEFAULT_SOURCE@", "toggle"]);
}

fn run_pactl(args: &[&str]) {
    let mut cmd = std::process::Command::new("pactl");
    cmd.args(args);
    if let Err(err) = crate::spawn_detached(&mut cmd) {
        tracing::warn!(?err, ?args, "pactl falhou");
    }
}

fn field<'a>(block: &'a str, key: &str) -> Option<&'a str> {
    block
        .lines()
        .find_map(|l| l.trim().strip_prefix(key).map(str::trim))
}

/// Apps gravando, de `pactl list source-outputs` (com `pactl list short
/// sources` para saber de qual fonte). Ficam de fora quem lê o monitor de uma
/// saída (gravar o som do sistema não é o microfone), fluxos pausados e os
/// medidores de nível (pavucontrol, configurações de som).
fn parse_recording(listing: &str, sources: &str) -> Vec<String> {
    let monitors: Vec<&str> = sources
        .lines()
        .filter_map(|l| {
            let mut cols = l.split('\t');
            let index = cols.next()?;
            cols.next()?.ends_with(".monitor").then_some(index)
        })
        .collect();
    let mut apps: Vec<String> = listing
        .split("\nSource Output #")
        .filter_map(|block| {
            let source = field(block, "Source:")?;
            let prop = |key: &str| {
                block.lines().find_map(|l| {
                    let (k, v) = l.trim().split_once(" = ")?;
                    (k == key).then(|| v.trim_matches('"'))
                })
            };
            if monitors.contains(&source)
                || field(block, "Corked:") == Some("yes")
                || prop("media.name").is_some_and(|m| m.contains("Peak detect"))
            {
                return None;
            }
            prop("application.name")
                .or_else(|| prop("application.process.binary"))
                .map(str::to_owned)
        })
        .collect();
    apps.sort();
    apps.dedup();
    apps
}

/// Ícone da saída para o aviso de troca: fone, monitor ou alto-falante.
/// Bluetooth e USB contam como fone (headsets, DACs de fone).
pub fn output_icon(sink: &str, description: &str, port: Option<&str>) -> &'static str {
    let sink = sink.to_lowercase();
    let desc = description.to_lowercase();
    let port = port.unwrap_or_default().to_lowercase();
    if port.contains("headphone")
        || port.contains("headset")
        || sink.contains("bluez")
        || sink.contains("usb")
        || ["fone", "headphone", "headset", "buds"]
            .iter()
            .any(|w| desc.contains(w))
    {
        "audio-headphones-symbolic"
    } else if sink.contains("hdmi") || port.contains("hdmi") || desc.contains("displayport") {
        "video-display-symbolic"
    } else {
        "audio-speakers-symbolic"
    }
}

/// Nome curto da saída para a ilha fechada: sem o perfil ("Estéreo
/// analógico") nem o nome do chip ("HD Audio Controller").
pub fn short_name(sink: &str, description: &str, port: Option<&str>) -> String {
    let port = port.unwrap_or_default();
    if port.contains("headphones") {
        return "Fone de ouvido".to_owned();
    }
    if port.contains("speaker") {
        return "Alto-falantes".to_owned();
    }
    if sink.contains("iec958") {
        return "Saída digital".to_owned();
    }
    // "… Digital Stereo (HDMI 2)": o que importa é o que está entre parênteses.
    if let Some((_, inner)) = description.rsplit_once('(')
        && let Some(inner) = inner.strip_suffix(')')
        && (inner.contains("HDMI") || inner.contains("DP"))
    {
        return inner.to_owned();
    }
    let mut name = description
        .split_once('(')
        .map_or(description, |(head, _)| head)
        .to_owned();
    for noise in [
        "Estéreo analógico",
        "Estéreo digital",
        "Analog Stereo",
        "Digital Stereo",
        "Mono analógico",
        "Analog Mono",
        "HD Audio Controller",
        "Audio Controller",
    ] {
        name = name.replace(noise, "");
    }
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        description.to_owned()
    } else {
        name
    }
}

/// Troca a saída padrão. Como em `set`, o resultado volta pelo `watch`.
pub fn set_default(name: &str) {
    let mut cmd = std::process::Command::new("pactl");
    cmd.args(["set-default-sink", name]);
    if let Err(err) = crate::spawn_detached(&mut cmd) {
        tracing::warn!(?err, "não consegui trocar a saída de áudio");
    }
}

/// Volume de um app no mixer: os fluxos de áudio dele (`sink-input`).
#[derive(Debug, Clone, PartialEq)]
pub struct AppVolume {
    pub streams: Vec<u32>,
    pub percent: u8,
}

/// Fluxos de áudio do programa `pid`: mesmo PID ou mesmo executável (o
/// Chrome toca o áudio num processo filho, não no que fala MPRIS).
pub async fn app_volume(pid: u32) -> Option<AppVolume> {
    let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok();
    let binary = exe
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned());
    let list = pactl().args(["list", "sink-inputs"]).output().await.ok()?;
    parse_app_volume(
        &String::from_utf8_lossy(&list.stdout),
        pid,
        binary.as_deref(),
    )
}

fn parse_app_volume(listing: &str, pid: u32, binary: Option<&str>) -> Option<AppVolume> {
    let pid = pid.to_string();
    let mine: Vec<SinkInput> = parse_sink_inputs(listing)
        .into_iter()
        .filter(|i| {
            i.pid.as_deref() == Some(pid.as_str())
                || (binary.is_some() && i.binary.as_deref() == binary)
        })
        .collect();
    if mine.is_empty() {
        return None;
    }
    Some(AppVolume {
        streams: mine.iter().map(|i| i.index).collect(),
        percent: average(mine.iter().map(|i| u32::from(i.percent))),
    })
}

fn parse_sink_inputs(listing: &str) -> Vec<SinkInput> {
    listing
        .split("Sink Input #")
        .skip(1)
        .filter_map(|block| {
            let index = block.lines().next()?.trim().parse().ok()?;
            let prop = |key: &str| {
                block.lines().find_map(|l| {
                    let (k, v) = l.trim().split_once(" = ")?;
                    (k == key).then(|| v.trim_matches('"').to_owned())
                })
            };
            let percent = average(
                field(block, "Volume:")
                    .into_iter()
                    .flat_map(|v| v.split('/'))
                    .filter_map(|part| part.trim().strip_suffix('%')?.parse::<u32>().ok()),
            );
            let binary = prop("application.process.binary");
            Some(SinkInput {
                index,
                app: prop("application.name")
                    .or_else(|| binary.clone())
                    .unwrap_or_else(|| format!("#{index}")),
                binary,
                pid: prop("application.process.id"),
                icon: prop("application.icon_name"),
                percent,
                muted: field(block, "Mute:") == Some("yes"),
            })
        })
        .collect()
}

/// Junta os fluxos do mesmo app (um app pode tocar vários ao mesmo tempo).
fn group_apps(inputs: Vec<SinkInput>) -> Vec<AppStream> {
    let mut apps: Vec<AppStream> = Vec::new();
    let mut sums: Vec<(u32, u32)> = Vec::new();
    for input in inputs {
        match apps.iter().position(|a| a.name == input.app) {
            Some(i) => {
                apps[i].streams.push(input.index);
                apps[i].muted &= input.muted;
                sums[i].0 += u32::from(input.percent);
                sums[i].1 += 1;
            }
            None => {
                apps.push(AppStream {
                    name: input.app,
                    icon: input.icon,
                    streams: vec![input.index],
                    percent: 0,
                    muted: input.muted,
                });
                sums.push((u32::from(input.percent), 1));
            }
        }
    }
    for (app, (sum, n)) in apps.iter_mut().zip(sums) {
        app.percent = (sum / n).min(u32::from(u8::MAX)) as u8;
    }
    apps
}

fn average(values: impl Iterator<Item = u32>) -> u8 {
    let (sum, n) = values.fold((0u32, 0u32), |(s, n), v| (s + v, n + 1));
    (sum / n.max(1)).min(u32::from(u8::MAX)) as u8
}

/// Liga/desliga o mudo dos fluxos de um app.
pub fn toggle_app_mute(streams: &[u32]) {
    for stream in streams {
        let mut cmd = std::process::Command::new("pactl");
        cmd.args(["set-sink-input-mute", &stream.to_string(), "toggle"]);
        if let Err(err) = crate::spawn_detached(&mut cmd) {
            tracing::warn!(?err, "não consegui mudar o mudo do app");
        }
    }
}

/// Liga/desliga o mudo da saída padrão.
pub fn toggle_mute() {
    let mut cmd = std::process::Command::new("pactl");
    cmd.args(["set-sink-mute", "@DEFAULT_SINK@", "toggle"]);
    if let Err(err) = crate::spawn_detached(&mut cmd) {
        tracing::warn!(?err, "não consegui mudar o mudo");
    }
}

/// Muda o volume dos fluxos de um app.
pub fn set_app(streams: &[u32], percent: u8) {
    for stream in streams {
        let mut cmd = std::process::Command::new("pactl");
        cmd.args([
            "set-sink-input-volume",
            &stream.to_string(),
            &format!("{percent}%"),
        ]);
        if let Err(err) = crate::spawn_detached(&mut cmd) {
            tracing::warn!(?err, "não consegui mudar o volume do app");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTING: &str = "Sink #1\n\tState: SUSPENDED\n\tName: hdmi\n\tDescription: Monitor HDMI\n\tMute: no\n\tVolume: front-left: 65536 / 100% / 0.00 dB,   front-right: 65536 / 100% / 0.00 dB\n\nSink #2\n\tName: usb\n\tDescription: Fone Estéreo analógico\n\tMute: yes\n\tVolume: front-left: 32768 /  50% / -18.06 dB,   front-right: 26214 /  40% / -23.88 dB\n";

    #[test]
    fn parses_default_sink_and_all_outputs() {
        let v = parse_sink(LISTING, "usb").unwrap();
        assert_eq!(v.description, "Fone Estéreo analógico");
        assert_eq!(v.percent, 45);
        assert!(v.muted);
        let names: Vec<_> = v.outputs.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, ["hdmi", "usb"]);
        assert!(parse_sink(LISTING, "nope").is_none());
    }

    #[test]
    fn lists_apps_recording_the_microphone() {
        let sources = "50\talsa_output.usb.analog-stereo.monitor\tPipeWire\ts32le 2ch 48000Hz\tSUSPENDED\n51\talsa_input.usb.mono\tPipeWire\ts16le 1ch 48000Hz\tRUNNING\n";
        let outputs = "Source Output #1\n\tSource: 51\n\tCorked: no\n\tProperties:\n\t\tmedia.name = \"RecordStream\"\n\t\tapplication.name = \"Discord\"\n\nSource Output #2\n\tSource: 50\n\tCorked: no\n\tProperties:\n\t\tapplication.name = \"OBS\"\n\nSource Output #3\n\tSource: 51\n\tCorked: no\n\tProperties:\n\t\tmedia.name = \"Peak detect\"\n\t\tapplication.name = \"pavucontrol\"\n\nSource Output #4\n\tSource: 51\n\tCorked: yes\n\tProperties:\n\t\tapplication.name = \"Zoom\"\n\nSource Output #5\n\tSource: 51\n\tCorked: no\n\tProperties:\n\t\tapplication.process.binary = \"arecord\"\n";
        assert_eq!(parse_recording(outputs, sources), ["Discord", "arecord"]);
        assert!(parse_recording("", sources).is_empty());
    }

    #[test]
    fn shortens_output_names() {
        let usb = "alsa_output.usb-XiiSound_Technology_Corporation_Fuxi-H3-00.analog-stereo";
        assert_eq!(
            short_name(usb, "Fuxi-H3  Estéreo analógico", None),
            "Fuxi-H3"
        );
        assert_eq!(
            output_icon(usb, "Fuxi-H3", None),
            "audio-headphones-symbolic"
        );
        let hdmi = "alsa_output.pci-0000_09_00.1.hdmi-stereo-extra1";
        let desc = "Navi 21/23 HDMI/DP Audio Controller Digital Stereo (HDMI 2)";
        assert_eq!(short_name(hdmi, desc, Some("hdmi-output-1")), "HDMI 2");
        assert_eq!(output_icon(hdmi, desc, None), "video-display-symbolic");
        let spdif = "alsa_output.pci-0000_0b_00.4.iec958-stereo";
        assert_eq!(
            short_name(spdif, "Starship/Matisse (IEC958)", None),
            "Saída digital"
        );
        let jack = Some("analog-output-headphones");
        assert_eq!(
            short_name("pci", "Áudio interno Estéreo analógico", jack),
            "Fone de ouvido"
        );
        assert_eq!(
            short_name("pci", "Áudio interno Estéreo analógico", None),
            "Áudio interno"
        );
        assert_eq!(
            output_icon("pci", "Áudio interno", None),
            "audio-speakers-symbolic"
        );
    }

    #[test]
    fn lists_microphones_without_monitors() {
        let sources = "Source #1\n\tName: usb.analog-stereo.monitor\n\tDescription: Monitor of Fone\n\tMute: no\n\tVolume: front-left: 65536 / 100% / 0.00 dB\nSource #2\n\tName: mic.analog\n\tDescription: Microfone\n\tMute: yes\n\tVolume: front-left: 52429 /  80% / -5.81 dB\n";
        let (inputs, mic) = parse_sources(sources, "mic.analog");
        assert_eq!(inputs.len(), 1);
        assert_eq!(inputs[0].description, "Microfone");
        let mic = mic.unwrap();
        assert_eq!((mic.percent, mic.muted), (80, true));
    }

    #[test]
    fn finds_app_streams_by_pid_or_binary() {
        let inputs = "Sink Input #10\n\tSink: 2\n\tVolume: front-left: 32768 /  50% / -18.06 dB,   front-right: 32768 /  50% / -18.06 dB\n\tProperties:\n\t\tapplication.name = \"Google Chrome\"\n\t\tapplication.process.id = \"61805\"\n\t\tapplication.process.binary = \"chrome\"\n\nSink Input #11\n\tVolume: front-left: 65536 / 100% / 0.00 dB\n\tProperties:\n\t\tapplication.process.id = \"999\"\n\t\tapplication.process.binary = \"spotify\"\n";
        // PID do MPRIS é outro processo do Chrome: casa pelo executável.
        let chrome = parse_app_volume(inputs, 60534, Some("chrome")).unwrap();
        assert_eq!(chrome.streams, [10]);
        assert_eq!(chrome.percent, 50);
        let spotify = parse_app_volume(inputs, 999, None).unwrap();
        assert_eq!(spotify.streams, [11]);
        assert!(parse_app_volume(inputs, 1, Some("firefox")).is_none());

        let apps = group_apps(parse_sink_inputs(inputs));
        let names: Vec<_> = apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Google Chrome", "spotify"]);
        assert_eq!(apps[0].percent, 50);
    }
}
