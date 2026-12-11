//! Bandeja de arquivos: arraste arquivos para a ilha e, depois, dela para
//! onde quiser (outra pasta, um app). A bandeja só guarda os caminhos; quem
//! copia ou move é o destino, ao soltar. Aqui ficam a lista, o ícone por tipo
//! de arquivo e a área de soltar; o arrasto e a gravação estão em `tray.rs`.

use std::path::{Path, PathBuf};

use cosmic::iced::widget::canvas::{self, Frame, Geometry, LineDash, Path as Shape, Stroke};
use cosmic::iced::{Color, Point, Rectangle, Size, mouse};
use cosmic::{Renderer, Theme};

/// Ícone da bandeja (desenho próprio, embutido; o tema só tem a bandeja de
/// entrada com seta).
pub const ICON_SVG: &[u8] = include_bytes!("../assets/icons/ilha-tray-symbolic.svg");

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tray {
    pub items: Vec<PathBuf>,
}

impl Tray {
    /// Acrescenta os arquivos que ainda não estão na bandeja. Diz se mudou.
    pub fn add(&mut self, paths: impl IntoIterator<Item = PathBuf>) -> bool {
        let before = self.items.len();
        for path in paths {
            if !self.items.contains(&path) {
                self.items.push(path);
            }
        }
        self.items.len() != before
    }

    /// Tira os que sumiram (apagados, ou movidos ao arrastar para fora).
    /// Diz se mudou.
    pub fn prune(&mut self) -> bool {
        let before = self.items.len();
        self.items.retain(|p| p.exists());
        self.items.len() != before
    }
}

/// Tipo do arquivo pela extensão, para escolher o ícone da bandeja.
pub fn file_kind(path: &Path) -> &'static str {
    if path.is_dir() {
        return "folder";
    }
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "pdf" => "pdf",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "avif" | "ico" => "image",
        "mp3" | "flac" | "ogg" | "wav" | "m4a" | "opus" | "wma" => "audio",
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "wmv" => "video",
        "zip" | "tar" | "gz" | "xz" | "zst" | "7z" | "rar" => "archive",
        "rs" | "py" | "js" | "ts" | "sh" | "ps1" | "bat" | "json" | "toml" | "html" | "css"
        | "c" | "h" => "code",
        "doc" | "docx" | "odt" => "document",
        "xls" | "xlsx" | "ods" => "sheet",
        "ppt" | "pptx" | "odp" => "slides",
        _ => "text",
    }
}

/// Contorno tracejado arredondado da área de soltar.
#[derive(Debug, Clone, Copy)]
pub struct DropZone {
    pub color: Color,
    pub radius: f32,
}

impl<Message> canvas::Program<Message, Theme, Renderer> for DropZone {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry<Renderer>> {
        let mut frame = Frame::new(renderer, bounds.size());
        let inset = 1.0;
        let shape = Shape::rounded_rectangle(
            Point::new(inset, inset),
            Size::new(bounds.width - 2.0 * inset, bounds.height - 2.0 * inset),
            self.radius.into(),
        );
        frame.stroke(
            &shape,
            Stroke {
                line_dash: LineDash {
                    segments: &[6.0, 5.0],
                    offset: 0,
                },
                ..Stroke::default().with_color(self.color).with_width(1.5)
            },
        );
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_without_duplicates() {
        let mut tray = Tray::default();
        assert!(tray.add([PathBuf::from("/a"), PathBuf::from("/b")]));
        assert!(!tray.add([PathBuf::from("/a")]));
        assert_eq!(tray.items.len(), 2);
    }

    #[test]
    fn prunes_missing_files() {
        let mut tray = Tray::default();
        tray.add([PathBuf::from("/nao/existe/mesmo"), std::env::temp_dir()]);
        assert!(tray.prune());
        assert_eq!(tray.items, [std::env::temp_dir()]);
    }
}
