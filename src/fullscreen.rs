//! Detecta janela em tela cheia na área de trabalho visível e qual janela
//! está focada.
//!
//! Abre uma conexão Wayland própria, numa thread, só para ouvir
//! `zcosmic_toplevel_info` (estado das janelas) e `ext_workspace` (qual área
//! de trabalho está ativa). O compositor avisa a cada mudança; não há polling.

use cosmic::cctk::sctk::output::{OutputHandler, OutputState};
use cosmic::cctk::sctk::reexports::calloop::EventLoop;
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
use cosmic::cctk::{delegate_toplevel_info, delegate_workspace, sctk};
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

    let registry_state = RegistryState::new(&globals);
    let toplevel_info_state = ToplevelInfoState::try_new(&registry_state, &qh)
        .ok_or_else(|| anyhow::anyhow!("compositor não expõe zcosmic_toplevel_info"))?;
    let mut state = State {
        // Precisa vir antes do WorkspaceState (os grupos referenciam outputs).
        output_state: OutputState::new(&globals, &qh),
        workspace_state: WorkspaceState::new(&registry_state, &qh),
        toplevel_info_state,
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
    sctk::registry_handlers![OutputState];
}

delegate_toplevel_info!(State);
delegate_workspace!(State);
sctk::delegate_output!(State);
sctk::delegate_registry!(State);
