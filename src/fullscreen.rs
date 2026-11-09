//! Detecta janela em tela cheia na área de trabalho visível e qual janela
//! está focada; também foca o terminal de uma sessão do Claude (`focus`).
//!
//! Abre uma conexão Wayland própria, numa thread, só para ouvir
//! `zcosmic_toplevel_info` (estado das janelas) e `ext_workspace` (qual área
//! de trabalho está ativa). O compositor avisa a cada mudança; não há polling.

use crate::agents::Provider;
use cosmic::cctk::sctk::output::{OutputHandler, OutputState};
use std::sync::OnceLock;

use cosmic::cctk::sctk::reexports::calloop::EventLoop;
use cosmic::cctk::sctk::reexports::calloop::channel::{self, Event as Command};
use cosmic::cctk::sctk::seat::{Capability, SeatHandler, SeatState};
use cosmic::cctk::toplevel_management::{ToplevelManagerHandler, ToplevelManagerState};
use cosmic::cctk::wayland_client::WEnum;
use cosmic::cctk::wayland_client::protocol::wl_seat::WlSeat;
use cosmic::cctk::sctk::reexports::calloop_wayland_source::WaylandSource;
use cosmic::cctk::sctk::reexports::protocols::ext::workspace::v1::client::ext_workspace_handle_v1;
use cosmic::cctk::sctk::registry::{ProvidesRegistryState, RegistryState};
use cosmic::cctk::toplevel_info::{ToplevelInfoHandler, ToplevelInfoState};
use cosmic::cctk::wayland_client::globals::registry_queue_init;
use cosmic::cctk::wayland_client::protocol::wl_output::WlOutput;
use cosmic::cctk::wayland_client::{Connection, QueueHandle};
use cosmic::cctk::wayland_protocols::ext::foreign_toplevel_list::v1::client::ext_foreign_toplevel_handle_v1::ExtForeignToplevelHandleV1;
use cosmic::cctk::workspace::{WorkspaceHandler, WorkspaceState};
use cosmic::cctk::cosmic_protocols::toplevel_info::v1::client::zcosmic_toplevel_handle_v1;
use cosmic::cctk::cosmic_protocols::toplevel_management::v1::client::zcosmic_toplevel_manager_v1;
use cosmic::cctk::{delegate_toplevel_info, delegate_toplevel_manager, delegate_workspace, sctk};
use futures::SinkExt;
use futures::channel::mpsc::Sender;
use futures::executor::block_on;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Windows {
    /// Há janela em tela cheia na área de trabalho ativa.
    pub fullscreen: bool,
    /// `app_id` da janela focada, se houver. (O título não: terminais o
    /// animam, o que mandaria uma mensagem por quadro.)
    pub focused: Option<String>,
}

/// Pedidos para focar um terminal, atendidos pela thread das janelas.
static FOCUS: OnceLock<channel::Sender<(Option<String>, Option<Provider>)>> = OnceLock::new();

/// Foca a janela de terminal cujo título contém `title` (o Claude Code põe
/// o título da sessão no terminal); sem ela, algum terminal.
pub fn focus(title: Option<String>, desktop: Option<Provider>) {
    if let Some(tx) = FOCUS.get() {
        let _ = tx.send((title, desktop));
    }
}

/// A janela é de um terminal (ou editor com terminal), onde o Claude roda.
pub fn is_terminal(app_id: &str) -> bool {
    if is_agent_desktop(Provider::Claude, app_id) || is_agent_desktop(Provider::Codex, app_id) {
        return false;
    }
    let id = app_id.to_lowercase();
    [
        "term",
        "kitty",
        "alacritty",
        "foot",
        "wezterm",
        "ghostty",
        "konsole",
        "code",
    ]
    .iter()
    .any(|k| id.contains(k))
}

/// Janela do Codex/ChatGPT desktop; não confunde o editor VS Code.
pub fn is_agent_desktop(provider: Provider, app_id: &str) -> bool {
    let id = app_id.to_lowercase();
    match provider {
        Provider::Claude => {
            id == "com.anthropic.claude" || id == "claude" || id == "claude-desktop"
        }
        Provider::Codex => id.contains("codex") || id.contains("chatgpt"),
    }
}

/// Stream que emite o estado das janelas sempre que ele muda.
pub fn watch() -> impl futures::Stream<Item = Windows> {
    cosmic::iced::stream::channel(4, |tx: Sender<Windows>| async move {
        std::thread::Builder::new()
            .name("ilha-fullscreen".into())
            .spawn(move || {
                if let Err(err) = run(tx) {
                    tracing::warn!(%err, "detecção de tela cheia desativada");
                }
            })
            .ok();
        // A thread envia direto pelo `tx`; esta future só mantém o stream vivo.
        futures::future::pending::<()>().await;
    })
}

fn run(tx: Sender<Windows>) -> anyhow::Result<()> {
    let conn = Connection::connect_to_env()?;
    let (globals, event_queue) = registry_queue_init(&conn)?;
    let qh = event_queue.handle();
    let mut event_loop = EventLoop::<State>::try_new()?;
    WaylandSource::new(conn, event_queue)
        .insert(event_loop.handle())
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    let (focus_tx, focus_rx) = channel::channel();
    let _ = FOCUS.set(focus_tx);
    event_loop
        .handle()
        .insert_source(focus_rx, |command, _, state: &mut State| {
            if let Command::Msg((title, desktop)) = command {
                state.focus(title.as_deref(), desktop);
            }
        })
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    let registry_state = RegistryState::new(&globals);
    let toplevel_info_state = ToplevelInfoState::try_new(&registry_state, &qh)
        .ok_or_else(|| anyhow::anyhow!("compositor não expõe zcosmic_toplevel_info"))?;
    let mut state = State {
        // Precisa vir antes do WorkspaceState (os grupos referenciam outputs).
        output_state: OutputState::new(&globals, &qh),
        workspace_state: WorkspaceState::new(&registry_state, &qh),
        toplevel_info_state,
        // Sem ele, só não dá para focar o terminal.
        toplevel_manager_state: ToplevelManagerState::try_new(&registry_state, &qh),
        seat_state: SeatState::new(&globals, &qh),
        registry_state,
        tx,
        last: None,
    };

    while !state.tx.is_closed() {
        event_loop.dispatch(None, &mut state)?;
    }
    Ok(())
}

struct State {
    registry_state: RegistryState,
    output_state: OutputState,
    workspace_state: WorkspaceState,
    toplevel_info_state: ToplevelInfoState,
    toplevel_manager_state: Option<ToplevelManagerState>,
    seat_state: SeatState,
    tx: Sender<Windows>,
    last: Option<Windows>,
}

impl State {
    fn fullscreen(&self) -> bool {
        let active: Vec<_> = self
            .workspace_state
            .workspace_groups()
            .flat_map(|g| g.workspaces.iter())
            .filter_map(|h| self.workspace_state.workspace_info(h))
            .filter(|w| w.state.contains(ext_workspace_handle_v1::State::Active))
            .map(|w| w.handle.clone())
            .collect();

        self.toplevel_info_state.toplevels().any(|t| {
            t.state
                .contains(&zcosmic_toplevel_handle_v1::State::Fullscreen)
                && !t
                    .state
                    .contains(&zcosmic_toplevel_handle_v1::State::Minimized)
                && t.workspace.iter().any(|w| active.contains(w))
        })
    }

    fn focus(&self, title: Option<&str>, desktop: Option<Provider>) {
        let (Some(manager), Some(seat)) = (
            self.toplevel_manager_state.as_ref(),
            self.seat_state.seats().next(),
        ) else {
            return;
        };
        let terminals: Vec<_> = self
            .toplevel_info_state
            .toplevels()
            .filter(|t| {
                desktop.map_or_else(
                    || is_terminal(&t.app_id),
                    |provider| is_agent_desktop(provider, &t.app_id),
                )
            })
            .collect();
        let target = title
            .and_then(|title| terminals.iter().find(|t| t.title.contains(title)))
            .or(terminals.first());
        if let Some(handle) = target.and_then(|t| t.cosmic_toplevel.as_ref()) {
            manager.manager.activate(handle, &seat);
        }
    }

    fn focused(&self) -> Option<String> {
        self.toplevel_info_state
            .toplevels()
            .find(|t| {
                t.state
                    .contains(&zcosmic_toplevel_handle_v1::State::Activated)
            })
            .map(|t| t.app_id.clone())
    }

    fn publish(&mut self) {
        let now = Windows {
            fullscreen: self.fullscreen(),
            focused: self.focused(),
        };
        if self.last.as_ref() != Some(&now) {
            tracing::debug!(?now, "janelas mudaram");
            self.last = Some(now.clone());
            let _ = block_on(self.tx.send(now));
        }
    }
}

impl ToplevelInfoHandler for State {
    fn toplevel_info_state(&mut self) -> &mut ToplevelInfoState {
        &mut self.toplevel_info_state
    }

    fn new_toplevel(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &ExtForeignToplevelHandleV1,
    ) {
    }

    fn update_toplevel(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &ExtForeignToplevelHandleV1,
    ) {
    }

    fn toplevel_closed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &ExtForeignToplevelHandleV1,
    ) {
        self.publish();
    }

    /// Fim de um lote de mudanças nas janelas.
    fn info_done(&mut self, _: &Connection, _: &QueueHandle<Self>) {
        self.publish();
    }
}

impl WorkspaceHandler for State {
    fn workspace_state(&mut self) -> &mut WorkspaceState {
        &mut self.workspace_state
    }

    /// Fim de um lote de mudanças nas áreas de trabalho (ex.: troca de área).
    fn done(&mut self) {
        self.publish();
    }
}

impl ToplevelManagerHandler for State {
    fn toplevel_manager_state(&mut self) -> &mut ToplevelManagerState {
        self.toplevel_manager_state
            .as_mut()
            .expect("só recebe eventos se o gerenciador existir")
    }

    fn capabilities(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: Vec<WEnum<zcosmic_toplevel_manager_v1::ZcosmicToplelevelManagementCapabilitiesV1>>,
    ) {
    }
}

impl SeatHandler for State {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}

    fn new_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat, _: Capability) {}

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: WlSeat,
        _: Capability,
    ) {
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
}

impl OutputHandler for State {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
}

impl ProvidesRegistryState for State {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    sctk::registry_handlers![OutputState, SeatState];
}

delegate_toplevel_info!(State);
delegate_toplevel_manager!(State);
sctk::delegate_seat!(State);
delegate_workspace!(State);
sctk::delegate_output!(State);
sctk::delegate_registry!(State);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_focus_does_not_mix_providers_or_the_code_editor() {
        assert!(is_agent_desktop(Provider::Claude, "com.anthropic.Claude"));
        assert!(!is_agent_desktop(Provider::Codex, "com.anthropic.Claude"));
        assert!(is_agent_desktop(Provider::Codex, "com.openai.chatgpt"));
        assert!(!is_agent_desktop(Provider::Claude, "com.openai.chatgpt"));
        assert!(!is_agent_desktop(Provider::Codex, "code"));
        assert!(is_terminal("code"));
        assert!(!is_terminal("com.openai.codex"));
        assert!(!is_terminal("com.anthropic.Claude"));
    }
}
