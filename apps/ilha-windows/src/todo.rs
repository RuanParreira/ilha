//! Lista de tarefas da ilha, salva em `%LOCALAPPDATA%\Ilha\tarefas.json`.

use std::io::Write;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub title: String,
    pub done: bool,
}

#[derive(Default)]
pub struct State {
    pub items: Vec<Task>,
    pub draft: String,
    /// Rolagem da lista (0 = topo, 1 = fim), para o indicador desenhado à mão.
    pub scroll: f32,
    /// Primeiro clique em "Limpar tudo" só pede confirmação.
    pub confirm_clear: bool,
    pub error: Option<String>,
    path: Option<PathBuf>,
    /// Lista salva ilegível: não sobrescrever o que o usuário tinha.
    blocked: bool,
}

impl State {
    pub fn load(&mut self) {
        let Some(root) = std::env::var_os("LOCALAPPDATA") else {
            self.blocked = true;
            self.error = Some("A pasta de dados do usuário está indisponível.".into());
            return;
        };
        self.open_path(PathBuf::from(root).join("Ilha").join("tarefas.json"));
    }

    fn open_path(&mut self, path: PathBuf) {
        let result = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice::<Vec<Task>>(&bytes).map_err(|_| ()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(_) => Err(()),
        };
        self.path = Some(path);
        match result {
            Ok(items) => {
                self.items = items;
                self.blocked = false;
                self.error = None;
            }
            Err(()) => {
                self.blocked = true;
                self.error =
                    Some("Não foi possível abrir as tarefas. A lista salva foi preservada.".into());
            }
        }
    }

    /// Grava num temporário e renomeia: uma falha no meio não corrompe a lista.
    fn save(&mut self, items: Vec<Task>) -> bool {
        if self.blocked {
            return false;
        }
        let result = (|| -> std::io::Result<()> {
            let path = self
                .path
                .as_ref()
                .ok_or_else(|| std::io::Error::other("pasta indisponível"))?;
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let bytes = serde_json::to_vec_pretty(&items).map_err(std::io::Error::other)?;
            let tmp = path.with_extension("json.tmp");
            let mut file = std::fs::File::create(&tmp)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(tmp, path)
        })();
        match result {
            Ok(()) => {
                self.items = items;
                self.error = None;
                true
            }
            Err(_) => {
                self.error = Some(
                    "Não foi possível salvar as tarefas. A lista anterior foi mantida.".into(),
                );
                false
            }
        }
    }

    pub fn add(&mut self) {
        let title = self.draft.trim();
        if title.is_empty() {
            return;
        }
        let mut items = self.items.clone();
        // Novas no topo, onde o olhar está.
        items.insert(
            0,
            Task {
                title: title.to_owned(),
                done: false,
            },
        );
        if self.save(items) {
            self.draft.clear();
        }
    }

    pub fn toggle(&mut self, index: usize) {
        let mut items = self.items.clone();
        if let Some(task) = items.get_mut(index) {
            task.done = !task.done;
            self.save(items);
        }
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.items.len() {
            let mut items = self.items.clone();
            items.remove(index);
            self.save(items);
        }
    }

    pub fn clear_done(&mut self) {
        let items: Vec<Task> = self.items.iter().filter(|t| !t.done).cloned().collect();
        if items.len() != self.items.len() {
            self.save(items);
        }
    }

    pub fn clear_all(&mut self) {
        if !self.items.is_empty() && self.save(Vec::new()) {
            self.scroll = 0.0;
        }
        self.confirm_clear = false;
    }

    pub fn pending(&self) -> usize {
        self.items.iter().filter(|task| !task.done).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("ilha-tarefas-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        dir.join("tarefas.json")
    }

    #[test]
    fn adds_toggles_removes_and_survives_reload() {
        let path = list();
        let mut state = State::default();
        state.open_path(path.clone());
        state.draft = "   ".into();
        state.add();
        assert!(state.items.is_empty(), "título vazio não vira tarefa");
        for title in ["Primeira", "Segunda"] {
            state.draft = title.into();
            state.add();
        }
        assert!(state.draft.is_empty());
        assert_eq!(state.items[0].title, "Segunda");
        state.toggle(1);
        assert_eq!(state.pending(), 1);
        let mut reloaded = State::default();
        reloaded.open_path(path.clone());
        assert_eq!(reloaded.items, state.items);
        reloaded.clear_done();
        assert_eq!(reloaded.items.len(), 1);
        let mut copy = reloaded.items.clone();
        copy.push(Task {
            title: "Extra".into(),
            done: false,
        });
        assert!(reloaded.save(copy));
        reloaded.clear_all();
        assert!(reloaded.items.is_empty() && !reloaded.confirm_clear);
        reloaded.draft = "Volta".into();
        reloaded.add();
        reloaded.remove(0);
        reloaded.remove(5);
        assert!(reloaded.items.is_empty());
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn unreadable_list_is_preserved() {
        let path = list();
        std::fs::write(&path, "lista danificada").unwrap();
        let mut state = State::default();
        state.open_path(path.clone());
        state.draft = "Nova".into();
        state.add();
        assert!(state.error.is_some() && state.blocked);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "lista danificada");
        assert_eq!(state.draft, "Nova", "o texto digitado não se perde");
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(path.parent().unwrap()).unwrap();
    }
}
