//! Referências de arquivos da bandeja Windows; os originais nunca são alterados aqui.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::tray_core::Tray;

#[derive(Default)]
pub struct State {
    pub files: Tray,
    pub error: Option<String>,
    pub hovered: bool,
    pub auto_opened: bool,
    pub close_pending: bool,
    /// Rolagem lateral dos cartões (0 = início, 1 = fim).
    pub scroll: f32,
    /// Itens marcados com um clique; arrastar um deles leva todos.
    pub selected: Vec<PathBuf>,
    path: Option<PathBuf>,
    blocked: bool,
}

impl State {
    pub fn load(&mut self) {
        let Some(root) = std::env::var_os("LOCALAPPDATA") else {
            self.blocked = true;
            self.error = Some("A pasta de dados do usuário está indisponível.".into());
            return;
        };
        self.open_path(PathBuf::from(root).join("Ilha").join("bandeja.json"));
    }

    fn open_path(&mut self, path: PathBuf) {
        let result = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice::<Vec<PathBuf>>(&bytes)
                .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err)),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(err) => Err(err),
        };
        self.path = Some(path);
        match result {
            Ok(items) if items.iter().all(|path| path.is_absolute()) => {
                self.files = Tray::default();
                self.files.add(items);
                self.blocked = false;
                self.error = None;
                self.prune();
            }
            _ => {
                self.blocked = true;
                self.error =
                    Some("Não foi possível abrir a bandeja. A lista salva foi preservada.".into());
            }
        }
    }

    fn save(&mut self, files: Tray) {
        if self.blocked {
            return;
        }
        let result = (|| -> std::io::Result<()> {
            let path = self
                .path
                .as_ref()
                .ok_or_else(|| std::io::Error::other("pasta indisponível"))?;
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let bytes = serde_json::to_vec_pretty(&files.items).map_err(std::io::Error::other)?;
            let tmp = path.with_extension("json.tmp");
            let mut file = std::fs::File::create(&tmp)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(tmp, path)
        })();
        match result {
            Ok(()) => {
                self.files = files;
                self.error = None;
            }
            Err(_) => {
                self.error =
                    Some("Não foi possível salvar a bandeja. A lista anterior foi mantida.".into())
            }
        }
    }

    pub fn add(&mut self, paths: Vec<PathBuf>) {
        let mut known: HashSet<PathBuf> = self
            .files
            .items
            .iter()
            .map(|path| path.canonicalize().unwrap_or_else(|_| path.clone()))
            .collect();
        let paths: Vec<_> = paths
            .into_iter()
            .filter(|path| path.is_absolute())
            .filter(|path| path.is_file() || path.is_dir())
            .filter(|path| path.canonicalize().is_ok_and(|key| known.insert(key)))
            .collect();
        let mut files = self.files.clone();
        if files.add(paths) {
            self.save(files);
        }
    }

    /// Tira da lista os arquivos que não existem mais (apagados ou movidos
    /// pelo Explorer), como a versão COSMIC faz.
    pub fn prune(&mut self) {
        let mut files = self.files.clone();
        if files.prune() {
            self.save(files);
        }
    }

    pub fn remove(&mut self, path: &Path) {
        self.remove_all(&[path.to_owned()]);
    }

    pub fn remove_all(&mut self, paths: &[PathBuf]) {
        let mut files = self.files.clone();
        files.items.retain(|item| !paths.contains(item));
        self.selected.retain(|item| !paths.contains(item));
        self.save(files);
    }

    /// Marca ou desmarca um item.
    pub fn toggle(&mut self, path: &Path) {
        if let Some(index) = self.selected.iter().position(|item| item == path) {
            self.selected.remove(index);
        } else if self.files.items.iter().any(|item| item == path) {
            self.selected.push(path.to_owned());
        }
    }

    /// O que arrastar a partir de `path`: a seleção, se ele faz parte dela
    /// (na ordem da bandeja); senão só ele.
    pub fn drag_set(&self, path: &Path) -> Vec<PathBuf> {
        if self.selected.iter().any(|item| item == path) {
            self.files
                .items
                .iter()
                .filter(|item| self.selected.contains(item))
                .cloned()
                .collect()
        } else {
            vec![path.to_owned()]
        }
    }

    pub fn clear(&mut self) {
        self.selected.clear();
        self.save(Tray::default());
    }

    pub fn enter(&mut self) {
        self.hovered = true;
        self.close_pending = false;
    }

    pub fn leave(&mut self) {
        self.hovered = false;
        self.close_pending = self.auto_opened;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directory() -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("ilha-bandeja-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn keeps_references_after_reload_deduplicates_and_never_deletes_the_original() {
        let dir = directory();
        let original = dir.join("Ação com espaços #1.txt");
        std::fs::write(&original, "original intacto").unwrap();
        let list = dir.join("bandeja.json");
        let mut state = State::default();
        state.open_path(list.clone());
        state.add(vec![
            original.clone(),
            original.clone(),
            PathBuf::from("relativo.txt"),
            dir.join("ausente"),
        ]);
        assert_eq!(
            state.files.items.as_slice(),
            std::slice::from_ref(&original)
        );
        state = State::default();
        state.open_path(list.clone());
        assert_eq!(
            state.files.items.as_slice(),
            std::slice::from_ref(&original)
        );
        state.remove(&original);
        assert!(state.files.items.is_empty());
        assert_eq!(
            std::fs::read_to_string(&original).unwrap(),
            "original intacto"
        );
        state.add(vec![original.clone()]);
        let tmp = list.with_extension("json.tmp");
        std::fs::create_dir(&tmp).unwrap();
        state.clear();
        assert!(state.error.is_some());
        assert_eq!(
            state.files.items.as_slice(),
            std::slice::from_ref(&original)
        );
        std::fs::remove_dir(tmp).unwrap();
        state.clear();
        assert!(state.files.items.is_empty());
        std::fs::remove_file(original).unwrap();
        std::fs::remove_file(list).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn files_removed_outside_the_island_leave_the_tray() {
        let dir = directory();
        let kept = dir.join("fica.txt");
        let gone = dir.join("some.txt");
        std::fs::write(&kept, "a").unwrap();
        std::fs::write(&gone, "b").unwrap();
        let list = dir.join("bandeja.json");
        let mut state = State::default();
        state.open_path(list.clone());
        state.add(vec![kept.clone(), gone.clone()]);
        std::fs::remove_file(&gone).unwrap();
        state.prune();
        assert_eq!(state.files.items.as_slice(), std::slice::from_ref(&kept));
        let mut reloaded = State::default();
        reloaded.open_path(list.clone());
        assert_eq!(
            reloaded.files.items, state.files.items,
            "salvo sem o sumido"
        );
        std::fs::remove_file(kept).unwrap();
        std::fs::remove_file(list).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn dragging_a_selected_item_takes_the_whole_selection() {
        let dir = directory();
        let [a, b, c] = ["a.txt", "b.txt", "c.txt"].map(|name| dir.join(name));
        for path in [&a, &b, &c] {
            std::fs::write(path, "x").unwrap();
        }
        let list = dir.join("bandeja.json");
        let mut state = State::default();
        state.open_path(list.clone());
        state.add(vec![a.clone(), b.clone(), c.clone()]);
        assert_eq!(state.drag_set(&b), vec![b.clone()], "sem seleção, só ele");
        state.toggle(&c);
        state.toggle(&a);
        assert_eq!(
            state.drag_set(&c),
            vec![a.clone(), c.clone()],
            "na ordem da bandeja"
        );
        assert_eq!(
            state.drag_set(&b),
            vec![b.clone()],
            "fora da seleção, só ele"
        );
        state.remove_all(&[a.clone(), c.clone()]);
        assert!(state.selected.is_empty());
        assert_eq!(state.files.items, vec![b.clone()]);
        for path in [a, b, c, list] {
            std::fs::remove_file(path).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn malformed_store_is_preserved_and_a_cancelled_hover_can_reenter() {
        let dir = directory();
        let list = dir.join("bandeja.json");
        std::fs::write(&list, "lista danificada").unwrap();
        let mut state = State::default();
        state.open_path(list.clone());
        state.clear();
        assert_eq!(std::fs::read_to_string(&list).unwrap(), "lista danificada");
        assert!(state.error.is_some());
        state.auto_opened = true;
        state.enter();
        state.leave();
        assert!(state.close_pending);
        state.enter();
        assert!(!state.close_pending);
        std::fs::remove_file(list).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
