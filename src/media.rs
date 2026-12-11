//! Sessões de mídia do Windows. WinRT e imagens ficam fora do loop da UI.

use std::collections::HashMap;
use std::sync::mpsc::{self, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cosmic::iced::Color;
use cosmic::iced::futures::channel::mpsc::{UnboundedReceiver, unbounded};
use cosmic::iced::widget::image::Handle;
use windows::ApplicationModel::AppInfo;
use windows::Foundation::{Size, TypedEventHandler};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    GetDIBits, GetObjectW,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::Win32::UI::Shell::{
    FOLDERID_AppsFolder, IShellItem, IShellItemImageFactory, KF_FLAG_DEFAULT,
    SHCreateItemFromParsingName, SHCreateItemInKnownFolder, SIGDN_NORMALDISPLAY, SIIGBF_ICONONLY,
};
use windows::core::{HSTRING, IUnknown, Interface, Owned};

const TICKS: f64 = 10_000_000.0;
const EPOCH_TICKS: i128 = 116_444_736_000_000_000;
/// Tolerância a pausas curtas, para seek e troca de faixa não encolherem a ilha.
const MEDIA_LINGER: Duration = Duration::from_secs(4);
const PLAYER_RETURN_DELAY: Duration = Duration::from_secs(1);
const COMMAND_ERROR_SHOWN: Duration = Duration::from_secs(5);
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
}

impl Track {
    fn read(properties: &Properties) -> windows::core::Result<Self> {
        Ok(Self {
            title: properties.Title()?.to_string(),
            artist: properties.Artist()?.to_string(),
            album: properties.AlbumTitle()?.to_string(),
        })
    }

    fn instagram_page_title(&self) -> Option<&str> {
        if !self.artist.is_empty() || !self.album.is_empty() {
            return None;
        }
        let title = without_counter(self.title.trim());
        matches!(
            title,
            "Instagram"
                | "Instagram • Mensagens"
                | "Instagram • Messages"
                | "Stories • Instagram"
                | "Reels • Instagram"
        )
        .then_some(title)
    }
}

/// Tira o contador de notificações da aba: "(3) Instagram" vira "Instagram".
fn without_counter(title: &str) -> &str {
    title
        .strip_prefix('(')
        .and_then(|value| value.split_once(')'))
        .filter(|(count, _)| !count.is_empty() && count.bytes().all(|c| c.is_ascii_digit()))
        .map_or(title, |(_, rest)| rest.trim())
}

#[derive(Debug, Clone)]
pub struct Player {
    pub id: String,
    pub app_name: String,
    pub track: Track,
    pub playing: bool,
    pub toggle: bool,
    pub next: bool,
    pub previous: bool,
    pub seek: bool,
    pub art: Option<Art>,
    pub length: Option<Duration>,
    position: Duration,
    observed: Instant,
    rate: f64,
    ended: bool,
}

#[derive(Debug, Clone)]
pub struct Art {
    pub handle: Handle,
    pub accent: Color,
    pub is_app_icon: bool,
}

impl Player {
    fn inactive(&self) -> Self {
        let mut stopped = self.clone();
        stopped.position = self.position();
        stopped.playing = false;
        stopped.toggle = false;
        stopped.next = false;
        stopped.previous = false;
        stopped.seek = false;
        stopped
    }

    pub fn display_title(&self) -> &str {
        if let Some(title) = self.track.instagram_page_title() {
            return title;
        }
        let title = self.track.title.trim();
        let rest = without_counter(title);
        if rest != title
            && self.app_name.eq_ignore_ascii_case("WhatsApp")
            && rest.eq_ignore_ascii_case("WhatsApp")
        {
            return "WhatsApp";
        }
        if title.is_empty() {
            "Sem título"
        } else {
            title
        }
    }

    pub fn position(&self) -> Duration {
        let elapsed = if self.playing {
            self.observed.elapsed().as_secs_f64() * self.rate
        } else {
            0.0
        };
        let position = self
            .position
            .saturating_add(Duration::from_secs_f64(elapsed));
        self.length.map_or(position, |length| position.min(length))
    }
}

#[derive(Debug, Default)]
pub struct Linger {
    last: Option<Player>,
    deadline: Option<Instant>,
}

impl Linger {
    pub fn update(&mut self, player: Option<&Player>, now: Instant) {
        self.expire(now);
        if player.is_some_and(|player| player.playing) {
            self.last = player.cloned();
            self.deadline = None;
            return;
        }
        if self.last.as_ref().is_some_and(|player| player.playing) {
            self.deadline = Some(now + MEDIA_LINGER);
        }
        if self.deadline.is_some() {
            // A sessão encerrada continua visível, mas não pode controlar outra faixa.
            if let Some(player) = player
                && self
                    .last
                    .as_ref()
                    .is_some_and(|last| last.id == player.id && last.track == player.track)
            {
                self.last = Some(player.clone());
            }
            if let Some(player) = &mut self.last {
                player.playing = false;
            }
        }
    }

    pub fn expire(&mut self, now: Instant) -> bool {
        if self.deadline.is_some_and(|deadline| now >= deadline) {
            self.last = None;
            self.deadline = None;
            true
        } else {
            false
        }
    }

    pub fn player(&self) -> Option<&Player> {
        self.last.as_ref()
    }
    pub fn pending(&self) -> bool {
        self.deadline.is_some()
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Action {
    PlayPause,
    Previous,
    Next,
    Seek(f32),
}

#[derive(Debug)]
enum Input {
    Refresh,
    /// Metadados de uma sessão mudaram (id dela).
    Metadata(String),
    Command {
        id: String,
        track: Track,
        action: Action,
    },
}

#[derive(Debug, Clone)]
pub struct Controller(Sender<Input>);

impl Controller {
    pub fn send(&self, id: &str, track: &Track, action: Action) -> Result<(), String> {
        self.0
            .send(Input::Command {
                id: id.to_owned(),
                track: track.clone(),
                action,
            })
            .map_err(|_| "Conexão com o player encerrada".to_owned())
    }
}

#[derive(Debug, Clone)]
pub struct Update {
    pub players: Vec<Player>,
    pub current: Option<String>,
    pub controller: Controller,
    pub error: Option<String>,
}

pub fn pick<'a>(
    players: &'a [Player],
    pinned: Option<&str>,
    current: Option<&str>,
) -> Option<&'a Player> {
    players
        .iter()
        .find(|player| Some(player.id.as_str()) == pinned)
        .or_else(|| {
            players
                .iter()
                .find(|player| player.playing && Some(player.id.as_str()) == current)
        })
        .or_else(|| players.iter().find(|player| player.playing))
        .or_else(|| {
            players
                .iter()
                .find(|player| Some(player.id.as_str()) == current)
        })
        .or_else(|| players.first())
}

pub fn select(
    players: &[Player],
    pinned: Option<&str>,
    current: Option<&str>,
    previous: Option<&Player>,
) -> Option<Player> {
    let picked = pick(players, pinned, current);
    let Some(previous) = previous else {
        return picked.cloned();
    };
    if picked.is_some_and(|player| player.playing || Some(player.id.as_str()) == pinned) {
        return picked.cloned();
    }
    let Some(live_previous) = players.iter().find(|player| player.id == previous.id) else {
        return picked.cloned();
    };
    if live_previous.track == previous.track {
        return Some(live_previous.clone());
    }
    // A faixa pausada anterior não pode enviar comandos para outra faixa na mesma sessão.
    Some(previous.inactive())
}

#[derive(Debug, Default)]
pub struct Selection {
    player: Option<Player>,
    return_at: Option<Instant>,
}

impl Selection {
    pub fn update(
        &mut self,
        players: &[Player],
        pinned: Option<&str>,
        current: Option<&str>,
        now: Instant,
    ) {
        let next = select(players, pinned, current, self.player.as_ref());
        let ended = self
            .player
            .as_ref()
            .is_some_and(|last| !players.iter().any(|player| player.id == last.id));
        let manual = players
            .iter()
            .any(|player| Some(player.id.as_str()) == pinned);
        if ended && !manual && !next.as_ref().is_some_and(|player| player.playing) {
            let deadline = *self.return_at.get_or_insert(now + PLAYER_RETURN_DELAY);
            if now < deadline {
                self.player = self.player.as_ref().map(Player::inactive);
                return;
            }
        }
        self.choose(next);
    }

    pub fn choose(&mut self, player: Option<Player>) {
        self.player = player;
        self.return_at = None;
    }

    pub fn player(&self) -> Option<&Player> {
        self.player.as_ref()
    }

    pub fn pending(&self) -> bool {
        self.return_at.is_some()
    }
}

pub fn other_started(old: &[Player], new: &[Player], pinned: &str) -> bool {
    !old.is_empty()
        && new.iter().any(|player| {
            player.id != pinned
                && player.playing
                && !old
                    .iter()
                    .any(|previous| previous.id == player.id && previous.playing)
        })
}

pub fn watch() -> UnboundedReceiver<Update> {
    let (output, receiver) = unbounded();
    let (input, commands) = mpsc::channel();
    std::thread::spawn(move || {
        let controller = Controller(input.clone());
        // SAFETY: a thread usa MTA por toda sua vida, com Uninitialize no Drop.
        let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        struct Apartment;
        impl Drop for Apartment {
            fn drop(&mut self) {
                unsafe {
                    RoUninitialize();
                }
            }
        }
        let _apartment = match initialized {
            Ok(()) => Apartment,
            Err(err) => {
                let _ = output.unbounded_send(Update {
                    players: vec![],
                    current: None,
                    controller,
                    error: Some(format!("Mídia indisponível: {err}")),
                });
                return;
            }
        };
        while !output.is_closed() {
            let manager = match Manager::RequestAsync().and_then(|operation| operation.get()) {
                Ok(manager) => manager,
                Err(err) => {
                    let _ = output.unbounded_send(Update {
                        players: vec![],
                        current: None,
                        controller: controller.clone(),
                        error: Some(format!("Mídia indisponível: {err}")),
                    });
                    std::thread::sleep(Duration::from_secs(10));
                    continue;
                }
            };
            let wake = input.clone();
            let sessions_token = manager
                .SessionsChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = wake.send(Input::Refresh);
                    Ok(())
                }))
                .ok();
            let wake = input.clone();
            let current_token = manager
                .CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = wake.send(Input::Refresh);
                    Ok(())
                }))
                .ok();
            let mut watched: Vec<Watched> = vec![];
            let mut covers = HashMap::new();
            let mut error: Option<(String, Instant)> = None;
            'read: while !output.is_closed() {
                let mut players = vec![];
                let mut read_error = None;
                let result = manager.GetSessions();
                if let Ok(sessions) = &result {
                    let sessions: Vec<_> = sessions.into_iter().collect();
                    watched.retain(|watch| sessions.contains(&watch.session));
                    for session in &sessions {
                        if !watched.iter().any(|watch| watch.session == *session) {
                            watched.push(Watched::new(session.clone(), &input));
                        }
                        match read_player(session, &mut covers) {
                            Ok(player) if !player.ended => players.push(player),
                            Ok(_) => {}
                            Err(err) => read_error = Some(format!("Falha ao ler o player: {err}")),
                        }
                    }
                    // Só sai do cache a sessão que sumiu: uma parada continua
                    // listada e, apagada, relia a capa a cada atualização.
                    let ids: Vec<String> =
                        sessions.iter().filter_map(|s| session_id(s).ok()).collect();
                    covers.retain(|id, _| ids.contains(id));
                }
                let current = manager
                    .GetCurrentSession()
                    .ok()
                    .and_then(|session| session_id(&session).ok());
                // Erro de comando fica alguns segundos: tirado na leitura seguinte,
                // o aviso que o player manda logo depois o apagava antes de ler.
                let status_error = error
                    .as_ref()
                    .filter(|(_, at)| at.elapsed() < COMMAND_ERROR_SHOWN)
                    .map(|(err, _)| err.clone())
                    .or_else(|| result.err().map(|err| format!("Falha ao ler mídia: {err}")))
                    .or(if players.is_empty() { read_error } else { None });
                let update = Update {
                    players,
                    current,
                    controller: controller.clone(),
                    error: status_error,
                };
                if output.unbounded_send(update).is_err() {
                    break;
                }
                let mut next = commands.recv_timeout(Duration::from_secs(10));
                loop {
                    match next {
                        Ok(Input::Command { id, track, action }) => {
                            let result = watched
                                .iter()
                                .find(|watch| {
                                    session_id(&watch.session).ok().as_deref() == Some(&id)
                                })
                                .ok_or_else(|| "O player foi fechado".to_owned())
                                .and_then(|watch| command(&watch.session, &track, action));
                            error = result.err().map(|err| (err, Instant::now()));
                        }
                        Ok(Input::Metadata(id)) => {
                            covers.remove(&id);
                        }
                        Ok(Input::Refresh) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break 'read,
                    }
                    // Uma troca de faixa manda vários avisos seguidos: junta os
                    // que já estão na fila numa releitura só.
                    match commands.try_recv() {
                        Ok(input) => next = Ok(input),
                        Err(_) => break,
                    }
                }
            }
            if let Some(token) = sessions_token {
                let _ = manager.RemoveSessionsChanged(token);
            }
            if let Some(token) = current_token {
                let _ = manager.RemoveCurrentSessionChanged(token);
            }
        }
    });
    receiver
}

struct Watched {
    session: Session,
    tokens: [Option<i64>; 3],
}

impl Watched {
    fn new(session: Session, input: &Sender<Input>) -> Self {
        let wake = input.clone();
        // Leva a sessão que mudou: só a capa dela é relida, não a de todas.
        let id = session_id(&session).unwrap_or_default();
        let media = session
            .MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                let _ = wake.send(Input::Metadata(id.clone()));
                Ok(())
            }))
            .ok();
        let wake = input.clone();
        let playback = session
            .PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                let _ = wake.send(Input::Refresh);
                Ok(())
            }))
            .ok();
        let wake = input.clone();
        let timeline = session
            .TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                let _ = wake.send(Input::Refresh);
                Ok(())
            }))
            .ok();
        Self {
            session,
            tokens: [media, playback, timeline],
        }
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        if let Some(token) = self.tokens[0] {
            let _ = self.session.RemoveMediaPropertiesChanged(token);
        }
        if let Some(token) = self.tokens[1] {
            let _ = self.session.RemovePlaybackInfoChanged(token);
        }
        if let Some(token) = self.tokens[2] {
            let _ = self.session.RemoveTimelinePropertiesChanged(token);
        }
    }
}

fn session_id(session: &Session) -> windows::core::Result<String> {
    // IUnknown fornece identidade estável enquanto a sessão permanece viva.
    Ok(format!("{:p}", session.cast::<IUnknown>()?.as_raw()))
}

/// Por sessão: faixa, capa (ou nenhuma) e nome do app já lidos.
type Covers = HashMap<String, (Track, Option<Art>, String)>;

fn read_player(session: &Session, covers: &mut Covers) -> windows::core::Result<Player> {
    let id = session_id(session)?;
    let source = session.SourceAppUserModelId()?.to_string();
    let properties = session.TryGetMediaPropertiesAsync()?.get()?;
    let track = Track::read(&properties)?;
    let playback = session.GetPlaybackInfo()?;
    let controls = playback.Controls()?;
    let status = playback.PlaybackStatus()?;
    let playing = status == Status::Playing;
    let timeline = session.GetTimelineProperties()?;
    let start = timeline.StartTime()?.Duration;
    let end = timeline.EndTime()?.Duration;
    let rate = playback
        .PlaybackRate()
        .and_then(|rate| rate.Value())
        .ok()
        .filter(|rate| rate.is_finite() && *rate > 0.0 && *rate <= 16.0)
        .unwrap_or(1.0);
    let now = EPOCH_TICKS
        + SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as i128
            / 100;
    let updated = timeline.LastUpdatedTime()?.UniversalTime;
    let elapsed = if playing && updated > 0 {
        ((now - updated as i128).max(0) as f64 / TICKS) * rate
    } else {
        0.0
    };
    let (position, length) = timeline_position(start, end, timeline.Position()?.Duration, elapsed);
    // A mesma faixa reaproveita capa e nome, inclusive "sem capa": sem isso,
    // cada aviso de play/posição baixava e decodificava a capa de novo. Capa
    // que chega depois vem com `MediaPropertiesChanged`, que limpa a entrada.
    let (art, name) = match covers.get(&id) {
        Some((cached, art, name)) if cached == &track => (art.clone(), name.clone()),
        _ => (
            // O navegador pode manter a capa da aba anterior ao publicar um título de página.
            track
                .instagram_page_title()
                .is_none()
                .then(|| read_art(&properties))
                .flatten()
                .or_else(|| read_app_art(&source))
                .or_else(|| read_shell_art(&source)),
            app_name(&source),
        ),
    };
    covers.insert(id.clone(), (track.clone(), art.clone(), name.clone()));
    Ok(Player {
        id,
        app_name: name,
        track,
        playing,
        toggle: controls.IsPlayPauseToggleEnabled()?
            || if playing {
                controls.IsPauseEnabled()?
            } else {
                controls.IsPlayEnabled()?
            },
        next: controls.IsNextEnabled()?,
        previous: controls.IsPreviousEnabled()?,
        seek: controls.IsPlaybackPositionEnabled()? && length.is_some(),
        art,
        length,
        position,
        observed: Instant::now(),
        rate,
        ended: playback_ended(status),
    })
}

fn playback_ended(status: Status) -> bool {
    matches!(status, Status::Closed | Status::Stopped)
}

fn timeline_position(
    start: i64,
    end: i64,
    position: i64,
    elapsed: f64,
) -> (Duration, Option<Duration>) {
    let length =
        (end > start).then(|| Duration::from_secs_f64((end as f64 - start as f64) / TICKS));
    let seconds = ((position as f64 - start as f64) / TICKS + elapsed).max(0.0);
    let position = Duration::from_secs_f64(seconds);
    (
        length.map_or(position, |length| position.min(length)),
        length,
    )
}

fn read_art(properties: &Properties) -> Option<Art> {
    Some(prepare_art(read_image(&properties.Thumbnail().ok()?)?))
}

fn read_app_art(source: &str) -> Option<Art> {
    // A identidade da sessão é do aplicativo; abas não identificam o site.
    let logo = AppInfo::GetFromAppUserModelId(&source.into())
        .ok()?
        .DisplayInfo()
        .ok()?
        .GetLogo(Size {
            Width: 224.0,
            Height: 224.0,
        })
        .ok()?;
    let image = read_image(&logo.cast().ok()?)?;
    let mut art = prepare_art(trim_logo(&image.to_rgba8())?);
    art.is_app_icon = true;
    Some(art)
}

fn app_name(source: &str) -> String {
    AppInfo::GetFromAppUserModelId(&source.into())
        .and_then(|app| app.DisplayInfo())
        .and_then(|info| info.DisplayName())
        .map(|name| name.to_string())
        .ok()
        .filter(|name| !name.trim().is_empty())
        .or_else(|| read_shell_name(source))
        .unwrap_or_else(|| {
            if source.contains('!') {
                "Player de mídia".into()
            } else {
                source.into()
            }
        })
}

fn shell_app(source: &str) -> Option<IShellItem> {
    if source.is_empty() || source.chars().any(|c| matches!(c, '\0' | '\\' | '/' | ':')) {
        return None;
    }
    // SAFETY: consulta somente a identidade registrada em AppsFolder.
    unsafe {
        SHCreateItemInKnownFolder(
            &FOLDERID_AppsFolder,
            KF_FLAG_DEFAULT,
            &HSTRING::from(source),
        )
        .ok()
    }
}

fn read_shell_name(source: &str) -> Option<String> {
    let app = shell_app(source)?;
    // SAFETY: GetDisplayName aloca a string; liberamos inclusive se a conversão falhar.
    let name = unsafe {
        let raw = app.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?;
        let name = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0.cast()));
        name
    }?;
    (!name.trim().is_empty()).then_some(name)
}

fn read_shell_art(source: &str) -> Option<Art> {
    let image = shell_image(&shell_app(source)?, 224)?;
    let mut art = prepare_art(trim_logo(&image)?);
    art.is_app_icon = true;
    Some(art)
}

/// Ícone do executável (`C:\...\chrome.exe`) para o mixer, em 48 px.
pub fn exe_icon(path: &str) -> Option<Handle> {
    // SAFETY: só cria o item do Shell para um caminho de arquivo.
    let item: IShellItem =
        unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None) }.ok()?;
    let image = shell_image(&item, 48)?;
    Some(Handle::from_rgba(
        image.width(),
        image.height(),
        image.into_raw(),
    ))
}

/// Ícone de um item do Shell com `side` px, em RGBA.
fn shell_image(item: &IShellItem, side: i32) -> Option<image::RgbaImage> {
    let factory = item.cast::<IShellItemImageFactory>().ok()?;
    // SAFETY: consulta somente o item do Shell; Owned libera o bitmap e o DC é liberado após a cópia.
    unsafe {
        let bitmap = Owned::new(
            factory
                .GetImage(SIZE { cx: side, cy: side }, SIIGBF_ICONONLY)
                .ok()?,
        );
        let mut dimensions = BITMAP::default();
        if GetObjectW(
            (*bitmap).into(),
            std::mem::size_of::<BITMAP>() as i32,
            Some((&mut dimensions as *mut BITMAP).cast()),
        ) != std::mem::size_of::<BITMAP>() as i32
        {
            return None;
        }
        let (width, height) = (dimensions.bmWidth, dimensions.bmHeight);
        if !(1..=4096).contains(&width) || !(1..=4096).contains(&height) {
            return None;
        }
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bytes = vec![0; width as usize * height as usize * 4];
        let lines = GetDIBits(
            dc,
            *bitmap,
            0,
            height as u32,
            Some(bytes.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        if lines != height {
            return None;
        }
        shell_bgra_image(width as u32, height as u32, bytes)
    }
}

fn shell_bgra_image(width: u32, height: u32, mut bytes: Vec<u8>) -> Option<image::RgbaImage> {
    let has_alpha = bytes.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0);
    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        if !has_alpha {
            pixel[3] = 255;
        } else if pixel[3] != 0 {
            let alpha = u32::from(pixel[3]);
            for channel in &mut pixel[..3] {
                *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    image::RgbaImage::from_raw(width, height, bytes)
}

fn read_image(reference: &IRandomAccessStreamReference) -> Option<image::DynamicImage> {
    let stream = reference.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > 8 * 1024 * 1024 {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
    if reader.LoadAsync(size as u32).ok()?.get().ok()? != size as u32 {
        return None;
    }
    let mut bytes = vec![0; size as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    let mut decoder = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    decoder.limits(limits);
    decoder.decode().ok()
}

fn trim_logo(image: &image::RgbaImage) -> Option<image::DynamicImage> {
    let (mut left, mut top, mut right, mut bottom) = (image.width(), image.height(), 0, 0);
    for (x, y, pixel) in image.enumerate_pixels() {
        if pixel[3] > 0 {
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + 1);
            bottom = bottom.max(y + 1);
        }
    }
    let width = right.checked_sub(left)?;
    let height = bottom.checked_sub(top)?;
    let side = width.max(height);
    if side == 0 {
        return None;
    }
    let cropped = image::imageops::crop_imm(image, left, top, width, height).to_image();
    // Mantém a proporção de logos retangulares antes do recorte quadrado da capa.
    let mut square = image::RgbaImage::new(side, side);
    image::imageops::overlay(
        &mut square,
        &cropped,
        ((side - width) / 2).into(),
        ((side - height) / 2).into(),
    );
    Some(image::DynamicImage::ImageRgba8(square))
}

fn prepare_art(image: image::DynamicImage) -> Art {
    let squareish =
        image.width().abs_diff(image.height()) <= image.width().max(image.height()) / 10;
    let side = image.width().min(image.height());
    let mut art = image
        .crop_imm(
            (image.width() - side) / 2,
            (image.height() - side) / 2,
            side,
            side,
        )
        .resize_exact(224, 224, image::imageops::FilterType::Triangle)
        .to_rgba8();
    let is_app_icon = squareish && thumbnail_is_icon(&art);
    if is_app_icon && let Some(trimmed) = trim_logo(&art) {
        art = trimmed
            .resize_exact(224, 224, image::imageops::FilterType::Triangle)
            .to_rgba8();
    }
    let accent = crate::wave::accent_color(&art);
    Art {
        handle: Handle::from_rgba(224, 224, art.into_raw()),
        accent,
        is_app_icon,
    }
}

fn thumbnail_is_icon(image: &image::RgbaImage) -> bool {
    // shortcut: miniaturas com muita transparência são logos; capas transparentes podem exigir identificação explícita do player.
    let total = u64::from(image.width()) * u64::from(image.height());
    let transparent = image.pixels().filter(|pixel| pixel[3] < 16).count() as u64;
    total > 0 && transparent < total && transparent * 5 >= total
}

fn command(session: &Session, expected: &Track, action: Action) -> Result<(), String> {
    let result = (|| -> windows::core::Result<bool> {
        let operation = match action {
            Action::PlayPause => {
                let info = session.GetPlaybackInfo()?;
                if info.Controls()?.IsPlayPauseToggleEnabled()? {
                    session.TryTogglePlayPauseAsync()?
                } else if info.PlaybackStatus()? == Status::Playing {
                    session.TryPauseAsync()?
                } else {
                    session.TryPlayAsync()?
                }
            }
            Action::Previous => session.TrySkipPreviousAsync()?,
            Action::Next => session.TrySkipNextAsync()?,
            Action::Seek(fraction) => {
                let properties = session.TryGetMediaPropertiesAsync()?.get()?;
                // shortcut: GSMTC não fornece ID de faixa; títulos idênticos
                // exigirão outra fonte de identidade se causarem seeks obsoletos.
                let timeline = session.GetTimelineProperties()?;
                let (start, end) = (timeline.StartTime()?.Duration, timeline.EndTime()?.Duration);
                let Some(position) =
                    seek_position(expected, &Track::read(&properties)?, start, end, fraction)
                else {
                    return Ok(false);
                };
                session.TryChangePlaybackPositionAsync(position)?
            }
        };
        operation.get()
    })();
    match result {
        Ok(true) => Ok(()),
        Ok(false) => Err("O player não aceitou o comando".into()),
        Err(err) => Err(format!("Falha no controle de mídia: {err}")),
    }
}

fn seek_position(
    expected: &Track,
    current: &Track,
    start: i64,
    end: i64,
    fraction: f32,
) -> Option<i64> {
    if expected != current || !fraction.is_finite() || end <= start {
        return None;
    }
    Some((start as f64 + (end as f64 - start as f64) * fraction.clamp(0.0, 1.0) as f64) as i64)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn app_logo_removes_transparent_margins_without_cutting_rectangular_marks() {
        let green = image::Rgba([0, 200, 80, 255]);
        for (width, height) in [(4, 4), (6, 2), (2, 6)] {
            let mut logo = image::RgbaImage::new(24, 24);
            for x in 7..7 + width {
                for y in 9..9 + height {
                    logo.put_pixel(x, y, green);
                }
            }
            let trimmed = trim_logo(&logo).unwrap().to_rgba8();
            let side = width.max(height);
            assert_eq!(trimmed.dimensions(), (side, side));
            assert_eq!(
                trimmed.pixels().filter(|p| p[3] > 0).count(),
                (width * height) as usize
            );
            assert_eq!(
                *trimmed.get_pixel((side - width) / 2, (side - height) / 2),
                green
            );
        }
    }

    #[test]
    fn app_logo_handles_empty_transparent_and_opaque_images() {
        assert!(trim_logo(&image::RgbaImage::new(0, 0)).is_none());
        assert!(
            trim_logo(&image::RgbaImage::from_pixel(
                24,
                24,
                image::Rgba([0, 255, 0, 0])
            ))
            .is_none()
        );
        let opaque = image::RgbaImage::from_pixel(24, 24, image::Rgba([0, 255, 0, 255]));
        assert_eq!(trim_logo(&opaque).unwrap().to_rgba8(), opaque);
    }

    #[test]
    fn transparent_round_thumbnail_uses_the_app_icon_frame() {
        let mut logo = image::RgbaImage::new(96, 96);
        for x in 0..96 {
            for y in 0..96 {
                let (dx, dy) = (x as i32 - 48, y as i32 - 48);
                if dx * dx + dy * dy < 48 * 48 {
                    logo.put_pixel(x, y, image::Rgba([40, 180, 80, 255]));
                }
            }
        }
        assert!(prepare_art(image::DynamicImage::ImageRgba8(logo)).is_app_icon);
    }

    #[test]
    fn shell_icon_pixels_restore_color_and_handle_legacy_alpha() {
        let image = shell_bgra_image(2, 1, vec![10, 20, 30, 255, 25, 50, 100, 128]).unwrap();
        assert_eq!(image.get_pixel(0, 0).0, [30, 20, 10, 255]);
        assert_eq!(image.get_pixel(1, 0).0, [199, 100, 50, 128]);
        let legacy = shell_bgra_image(1, 1, vec![10, 20, 30, 0]).unwrap();
        assert_eq!(legacy.get_pixel(0, 0).0, [30, 20, 10, 255]);
        assert!(shell_bgra_image(1, 1, vec![0; 3]).is_none());
    }

    #[test]
    fn shell_icon_lookup_rejects_paths_urls_and_empty_identifiers() {
        for source in [
            "",
            "Chrome\0outro",
            "../Chrome",
            "\\\\server\\icon",
            "https:Chrome",
        ] {
            assert!(read_shell_art(source).is_none());
            assert!(read_shell_name(source).is_none());
        }
    }

    #[test]
    #[ignore = "requer app web instalado pelo Chrome com sessão de mídia ativa"]
    fn live_web_app_names() {
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED).unwrap();
        }
        let manager = Manager::RequestAsync().unwrap().get().unwrap();
        let mut found = 0;
        for session in manager.GetSessions().unwrap() {
            let source = session.SourceAppUserModelId().unwrap().to_string();
            if !source.contains("._crx_") {
                continue;
            }
            let name = read_shell_name(&source).expect("app registrado deve ter nome legível");
            assert_ne!(name, source);
            assert_eq!(app_name(&source), name);
            println!("{source}: nome={name}");
            found += 1;
        }
        assert!(found > 0, "nenhuma sessão de app web disponível");
        drop(manager);
        unsafe {
            RoUninitialize();
        }
    }

    #[test]
    #[ignore = "requer Google Chrome registrado no Windows"]
    fn live_chrome_shell_icon() {
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED).unwrap();
        }
        let art =
            read_shell_art("Chrome").expect("logo registrada do Chrome deve estar disponível");
        assert!(art.is_app_icon);
        assert!(read_shell_art("Ilha.AppInexistente.0123456789").is_none());
        drop(art);
        unsafe {
            RoUninitialize();
        }
    }

    #[test]
    fn opaque_covers_rounded_corners_and_landscape_images_keep_cover_size() {
        let mut cover = image::RgbaImage::from_pixel(96, 96, image::Rgba([80, 120, 180, 255]));
        assert!(!prepare_art(image::DynamicImage::ImageRgba8(cover.clone())).is_app_icon);
        for x in 0..8 {
            for y in 0..8 {
                for (px, py) in [(x, y), (95 - x, y), (x, 95 - y), (95 - x, 95 - y)] {
                    cover.put_pixel(px, py, image::Rgba([0, 0, 0, 0]));
                }
            }
        }
        assert!(!prepare_art(image::DynamicImage::ImageRgba8(cover)).is_app_icon);
        let mut landscape = image::RgbaImage::new(160, 90);
        landscape.put_pixel(80, 45, image::Rgba([80, 120, 180, 255]));
        assert!(!prepare_art(image::DynamicImage::ImageRgba8(landscape)).is_app_icon);
        assert!(!thumbnail_is_icon(&image::RgbaImage::new(0, 0)));
        assert!(!thumbnail_is_icon(&image::RgbaImage::new(96, 96)));
    }

    pub(crate) fn update(players: Vec<Player>) -> Update {
        Update {
            players,
            current: None,
            controller: {
                // O receptor fica vivo para os comandos do teste serem aceitos.
                let (input, commands) = mpsc::channel();
                std::mem::forget(commands);
                Controller(input)
            },
            error: None,
        }
    }

    pub(crate) fn at(mut player: Player, position: Duration) -> Player {
        player.position = position;
        player
    }

    pub(crate) fn player(id: &str, playing: bool) -> Player {
        Player {
            id: id.into(),
            app_name: id.into(),
            track: Track {
                title: "Faixa".into(),
                artist: "Artista".into(),
                album: String::new(),
            },
            playing,
            toggle: true,
            previous: true,
            next: true,
            seek: true,
            art: None,
            position: Duration::from_secs(20),
            observed: Instant::now(),
            rate: 1.0,
            ended: false,
            length: Some(Duration::from_secs(120)),
        }
    }

    #[test]
    fn whatsapp_counter_is_hidden_only_in_the_app_title() {
        let mut player = player("whatsapp", true);
        player.app_name = "WhatsApp".into();
        for title in ["(3) WhatsApp", "(12) WhatsApp", "  (1) WhatsApp  "] {
            player.track.title = title.into();
            assert_eq!(player.display_title(), "WhatsApp");
            assert_eq!(
                player.track.title, title,
                "preserva os metadados dos comandos"
            );
        }
        for title in ["(3) Música", "() WhatsApp", "(live) WhatsApp", "WhatsApp"] {
            player.track.title = title.into();
            assert_eq!(player.display_title(), title);
        }
        player.app_name = "Chrome".into();
        player.track.title = "(3) WhatsApp".into();
        assert_eq!(player.display_title(), "(3) WhatsApp");
        player.track.title = "  ".into();
        assert_eq!(player.display_title(), "Sem título");
    }

    #[test]
    fn instagram_page_counter_is_hidden_without_changing_sections_or_song_titles() {
        let mut player = player("browser", true);
        player.app_name = "Chrome".into();
        player.track.artist.clear();
        for (title, expected) in [
            ("(6) Instagram", "Instagram"),
            ("(5) Instagram • Mensagens", "Instagram • Mensagens"),
            ("(12) Instagram • Messages", "Instagram • Messages"),
            ("(6) Stories • Instagram", "Stories • Instagram"),
            ("Stories • Instagram", "Stories • Instagram"),
            ("Instagram", "Instagram"),
            ("Instagram • Mensagens", "Instagram • Mensagens"),
            ("(6) Uma música", "(6) Uma música"),
            ("(live) Instagram", "(live) Instagram"),
            ("() Instagram", "() Instagram"),
        ] {
            player.track.title = title.into();
            assert_eq!(player.display_title(), expected);
            assert_eq!(player.track.title, title);
        }
        player.track.title = "(6) Instagram".into();
        player.track.artist = "Artista".into();
        assert_eq!(player.display_title(), "(6) Instagram");
        player.track.artist.clear();
        player.track.album = "Álbum".into();
        assert_eq!(player.display_title(), "(6) Instagram");
    }

    #[test]
    fn generic_instagram_pages_are_distinguished_from_tracks_with_the_same_title() {
        let mut track = Track {
            title: String::new(),
            artist: String::new(),
            album: String::new(),
        };
        for title in [
            "Instagram",
            "(6) Instagram",
            "Stories • Instagram",
            "Reels • Instagram",
            "Instagram • Mensagens",
            "(5) Instagram • Messages",
        ] {
            track.title = title.into();
            assert!(
                track.instagram_page_title().is_some(),
                "página genérica usa a logo do aplicativo"
            );
        }
        track.title = "Título específico do vídeo".into();
        assert!(track.instagram_page_title().is_none());
        track.title = "Instagram".into();
        track.artist = "Artista da música".into();
        assert!(
            track.instagram_page_title().is_none(),
            "faixa com artista mantém sua capa"
        );
        track.artist.clear();
        track.album = "Álbum".into();
        assert!(
            track.instagram_page_title().is_none(),
            "faixa com álbum mantém sua capa"
        );
    }

    #[test]
    fn selection_respects_pin_and_recovers_when_session_disappears() {
        let players = vec![player("paused", false), player("playing", true)];
        assert_eq!(
            pick(&players, Some("paused"), Some("playing")).unwrap().id,
            "paused"
        );
        assert_eq!(
            pick(&players, Some("closed"), Some("paused")).unwrap().id,
            "playing"
        );
        assert_eq!(pick(&players[..1], None, None).unwrap().id, "paused");
        assert!(pick(&[], None, None).is_none());
    }

    #[test]
    fn paused_audio_keeps_focus_but_ended_audio_returns_to_the_video() {
        let video = player("video", false);
        let audio = player("audio", true);
        let mut selected = select(std::slice::from_ref(&video), None, Some("video"), None);
        selected = select(
            &[video.clone(), audio.clone()],
            None,
            Some("audio"),
            selected.as_ref(),
        );
        assert_eq!(selected.as_ref().unwrap().id, "audio");

        let mut paused = audio.clone();
        paused.playing = false;
        selected = select(
            &[video.clone(), paused],
            None,
            Some("video"),
            selected.as_ref(),
        );
        assert_eq!(selected.as_ref().unwrap().id, "audio");
        assert!(!selected.as_ref().unwrap().playing);
        assert!(
            selected.as_ref().unwrap().toggle,
            "a sessão pausada permite retomar"
        );

        selected = select(
            std::slice::from_ref(&video),
            None,
            Some("video"),
            selected.as_ref(),
        );
        let ended = selected.as_ref().unwrap();
        assert_eq!(ended.id, "video");
        assert!(!ended.playing);
        assert!(ended.toggle, "o vídeo disponível permite retomar");
        let position = ended.position();
        selected = select(
            std::slice::from_ref(&video),
            None,
            Some("video"),
            selected.as_ref(),
        );
        assert_eq!(selected.as_ref().unwrap().position(), position);
        assert!(select(&[], None, None, selected.as_ref()).is_none());

        let mut resumed_video = video.clone();
        resumed_video.playing = true;
        assert_eq!(
            select(&[resumed_video], None, Some("video"), selected.as_ref())
                .unwrap()
                .id,
            "video"
        );
        assert_eq!(
            select(&[video], Some("video"), Some("video"), selected.as_ref())
                .unwrap()
                .id,
            "video"
        );
    }

    #[test]
    fn paused_old_track_in_the_same_browser_does_not_replace_selected_audio() {
        let mut audio = player("browser", true);
        audio.track.title = "Áudio atual".into();
        let old_video = player("browser", false);
        let selected = select(
            std::slice::from_ref(&old_video),
            None,
            Some("browser"),
            Some(&audio),
        )
        .unwrap();
        assert_eq!(selected.track, audio.track);
        assert!(!selected.playing && !selected.toggle && !selected.seek);
        let manual = select(
            std::slice::from_ref(&old_video),
            Some("browser"),
            Some("browser"),
            Some(&selected),
        )
        .unwrap();
        assert_eq!(manual.track, old_video.track);
        assert!(select(&[], None, None, None).is_none());
    }

    #[test]
    fn only_stopped_and_closed_sessions_are_finished() {
        assert!(playback_ended(Status::Stopped));
        assert!(playback_ended(Status::Closed));
        for status in [
            Status::Paused,
            Status::Playing,
            Status::Changing,
            Status::Opened,
        ] {
            assert!(!playback_ended(status));
        }
    }

    #[test]
    fn next_audio_cancels_delayed_return_and_manual_pause_does_not_start_it() {
        let start = Instant::now();
        let video = player("video", false);
        let audio = player("audio", true);
        let mut selection = Selection::default();
        selection.choose(Some(audio));
        selection.update(std::slice::from_ref(&video), None, Some("video"), start);
        assert_eq!(selection.player().unwrap().id, "audio");
        assert!(selection.pending());
        assert!(!selection.player().unwrap().playing && !selection.player().unwrap().toggle);

        let next = player("next-audio", true);
        selection.update(
            &[video.clone(), next.clone()],
            None,
            Some("next-audio"),
            start + Duration::from_millis(500),
        );
        assert_eq!(selection.player().unwrap().id, "next-audio");
        assert!(!selection.pending());
        let mut paused = next;
        paused.playing = false;
        selection.update(
            &[video, paused],
            None,
            Some("video"),
            start + Duration::from_secs(2),
        );
        assert_eq!(selection.player().unwrap().id, "next-audio");
        assert!(selection.player().unwrap().toggle);
        assert!(!selection.pending());
    }

    #[test]
    fn delayed_return_expires_once_even_with_repeated_updates() {
        let start = Instant::now();
        let video = player("video", false);
        let mut selection = Selection::default();
        selection.choose(Some(player("audio", true)));
        for millis in [0, 300, 900] {
            selection.update(
                std::slice::from_ref(&video),
                None,
                Some("video"),
                start + Duration::from_millis(millis),
            );
            assert_eq!(selection.player().unwrap().id, "audio");
        }
        selection.update(
            std::slice::from_ref(&video),
            None,
            Some("video"),
            start + PLAYER_RETURN_DELAY,
        );
        assert_eq!(selection.player().unwrap().id, "video");
        assert!(!selection.player().unwrap().playing);
        assert!(!selection.pending());
    }

    #[test]
    fn delayed_return_clears_without_another_player_and_manual_choice_is_immediate() {
        let start = Instant::now();
        let mut selection = Selection::default();
        selection.choose(Some(player("audio", true)));
        selection.update(&[], None, None, start);
        assert!(selection.player().is_some());
        selection.update(&[], None, None, start + PLAYER_RETURN_DELAY);
        assert!(selection.player().is_none());
        assert!(!selection.pending());

        selection.choose(Some(player("audio", true)));
        let video = player("video", false);
        selection.update(std::slice::from_ref(&video), None, Some("video"), start);
        selection.update(
            std::slice::from_ref(&video),
            Some("video"),
            Some("video"),
            start + Duration::from_millis(100),
        );
        assert_eq!(selection.player().unwrap().id, "video");
        assert!(!selection.pending());
    }

    #[test]
    fn timeline_handles_offset_stale_positions_and_live_streams() {
        let second = 10_000_000;
        let (position, length) = timeline_position(10 * second, 110 * second, 40 * second, 2.0);
        assert_eq!(position, Duration::from_secs(32));
        assert_eq!(length, Some(Duration::from_secs(100)));
        assert_eq!(timeline_position(0, second, -second, 0.0).0, Duration::ZERO);
        assert_eq!(
            timeline_position(0, second, 20 * second, 0.0).0,
            Duration::from_secs(1)
        );
        assert!(timeline_position(0, 0, second, 0.0).1.is_none());
    }

    #[test]
    fn paused_position_stays_still_and_running_position_stops_at_end() {
        let mut paused = player("paused", false);
        paused.observed = Instant::now() - Duration::from_secs(10);
        assert_eq!(paused.position(), Duration::from_secs(20));
        paused.playing = true;
        paused.observed = Instant::now() - Duration::from_secs(200);
        assert_eq!(paused.position(), Duration::from_secs(120));
    }

    #[test]
    fn seek_rejects_obsolete_track_and_invalid_range_or_fraction() {
        let expected = player("one", false).track;
        let mut changed = expected.clone();
        changed.title = "Outra faixa".into();
        assert_eq!(
            seek_position(&expected, &expected, 100, 200, 0.5),
            Some(150)
        );
        assert_eq!(
            seek_position(&expected, &expected, 100, 200, 2.0),
            Some(200)
        );
        assert_eq!(seek_position(&expected, &changed, 100, 200, 0.5), None);
        assert_eq!(
            seek_position(&expected, &expected, 100, 200, f32::NAN),
            None
        );
        assert_eq!(seek_position(&expected, &expected, 100, 100, 0.5), None);
    }

    #[test]
    fn newly_playing_session_overrides_pin_without_changing_it_on_every_update() {
        let old = vec![player("selected", false), player("other", false)];
        let new = vec![player("selected", false), player("other", true)];
        assert!(other_started(&old, &new, "selected"));
        assert!(!other_started(&new, &new, "selected"));
        assert!(!other_started(&[], &new, "selected"));
        assert!(other_started(&old, &[player("new", true)], "selected"));
    }

    #[test]
    fn seek_gaps_keep_compact_media_and_resume_cancels_expiration() {
        let now = Instant::now();
        let mut linger = Linger::default();
        let playing = player("video", true);
        let paused = player("video", false);
        linger.update(Some(&playing), now);
        linger.update(Some(&paused), now + Duration::from_secs(1));
        assert!(
            linger.player().is_some(),
            "seek não pode tirar o modo compacto"
        );
        assert!(!linger.player().unwrap().playing);
        linger.update(None, now + Duration::from_secs(2));
        assert_eq!(
            linger.player().unwrap().id,
            "video",
            "preserva capa quando a sessão some"
        );
        linger.update(Some(&playing), now + Duration::from_secs(3));
        assert!(!linger.pending());
        assert!(!linger.expire(now + Duration::from_secs(8)));
        assert!(linger.player().unwrap().playing);
    }

    #[test]
    fn real_pause_expires_without_extending_on_repeated_metadata() {
        let now = Instant::now();
        let mut linger = Linger::default();
        let playing = player("video", true);
        let paused = player("video", false);
        linger.update(Some(&playing), now);
        linger.update(Some(&paused), now + Duration::from_secs(1));
        linger.update(Some(&paused), now + Duration::from_secs(4));
        assert!(!linger.expire(now + Duration::from_millis(4999)));
        assert!(linger.expire(now + Duration::from_secs(5)));
        assert!(linger.player().is_none());
        linger.update(Some(&paused), now + Duration::from_secs(6));
        assert!(linger.player().is_none(), "pausa não reinicia a tolerância");
    }

    #[test]
    fn stopping_audio_does_not_restore_an_older_paused_video() {
        let now = Instant::now();
        for same_session in [false, true] {
            let mut linger = Linger::default();
            let video = player("video", true);
            let mut paused_video = video.clone();
            paused_video.playing = false;
            let mut audio = player(if same_session { "video" } else { "audio" }, true);
            audio.track.title = "Áudio novo".into();

            linger.update(Some(&video), now);
            linger.update(Some(&paused_video), now + Duration::from_secs(1));
            assert!(linger.expire(now + Duration::from_secs(5)));
            linger.update(Some(&audio), now + Duration::from_secs(6));
            // O Windows volta a selecionar o vídeo antigo quando o áudio acaba.
            linger.update(Some(&paused_video), now + Duration::from_secs(7));
            assert_eq!(linger.player().unwrap().track, audio.track);
            assert!(!linger.player().unwrap().playing);
            linger.update(Some(&paused_video), now + Duration::from_secs(9));
            assert!(!linger.expire(now + Duration::from_millis(10999)));
            assert!(linger.expire(now + Duration::from_secs(11)));
            linger.update(Some(&paused_video), now + Duration::from_secs(12));
            assert!(linger.player().is_none());
            linger.update(Some(&video), now + Duration::from_secs(13));
            assert_eq!(linger.player().unwrap().track, video.track);
            assert!(linger.player().unwrap().playing);
        }
    }

    #[test]
    #[ignore = "consulta as sessões reais de mídia do Windows"]
    fn live_session_snapshot() {
        use cosmic::iced::futures::{StreamExt, executor::block_on};
        let update = block_on(watch().next()).expect("monitor deve emitir um estado inicial");
        assert!(update.error.is_none(), "{:?}", update.error);
        println!(
            "Sessões: {}; tocando: {}; capas: {}; seek: {}",
            update.players.len(),
            update
                .players
                .iter()
                .filter(|player| player.playing)
                .count(),
            update
                .players
                .iter()
                .filter(|player| player.art.is_some())
                .count(),
            update.players.iter().filter(|player| player.seek).count()
        );
    }

    #[test]
    #[ignore = "diagnóstico das capas fornecidas pelos players locais"]
    fn live_art_diagnostics() {
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED).unwrap();
        }
        let manager = Manager::RequestAsync().unwrap().get().unwrap();
        let sessions = manager.GetSessions().unwrap();
        println!(
            "Sessões disponíveis para diagnóstico: {}",
            sessions.Size().unwrap()
        );
        for session in sessions {
            let source = session.SourceAppUserModelId().unwrap().to_string();
            let player = read_player(&session, &mut Covers::new()).unwrap();
            println!(
                "{source}: nome={}, contador_omitido={}",
                player.app_name,
                player.display_title() != player.track.title.trim()
                    && !player.track.title.trim().is_empty()
            );
            let app_art = read_app_art(&source);
            println!(
                "{source}: tocando={}, logo_do_app={}",
                session.GetPlaybackInfo().unwrap().PlaybackStatus().unwrap() == Status::Playing,
                app_art.is_some()
            );
            if app_art.is_some() {
                assert!(
                    read_player(&session, &mut Covers::new())
                        .unwrap()
                        .art
                        .is_some()
                );
            }
            let result = (|| -> Result<(), Box<dyn std::error::Error>> {
                let properties = session.TryGetMediaPropertiesAsync()?.get()?;
                let stream = properties.Thumbnail()?.OpenReadAsync()?.get()?;
                let size = stream.Size()?;
                println!("{source}: bytes={size}, tipo={}", stream.ContentType()?);
                if size == 0 || size > 8 * 1024 * 1024 {
                    return Err("tamanho fora do limite".into());
                }
                let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
                let loaded = reader.LoadAsync(size as u32)?.get()?;
                println!("{source}: recebidos={loaded}");
                let mut bytes = vec![0; loaded as usize];
                reader.ReadBytes(&mut bytes)?;
                println!("{source}: formato={:?}", image::guess_format(&bytes));
                println!(
                    "{source}: capa_decodificada={}",
                    read_art(&properties).is_some()
                );
                Ok(())
            })();
            if let Err(err) = result {
                println!("{source}: capa indisponível: {err}");
            }
        }
        drop(manager);
        unsafe {
            RoUninitialize();
        }
    }
}
