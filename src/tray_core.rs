//! Bandeja de arquivos: arraste arquivos para a ilha e, depois, dela para
//! onde quiser (outra pasta, um app). A bandeja só guarda os caminhos; quem
//! copia ou move é o destino, ao soltar. A lista sobrevive a reinícios em
//! `~/.cache/ilha/bandeja` (um caminho por linha).

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use cosmic::iced::clipboard::mime::AsMimeTypes;
use cosmic::iced::widget::canvas::{self, Frame, Geometry, LineDash, Path as Shape, Stroke};
use cosmic::iced::{Color, Point, Rectangle, Size, mouse};
use cosmic::{Renderer, Theme};

/// Ícone da bandeja (desenho próprio, embutido; o tema só tem a bandeja de
/// entrada com seta). `faded_icon` reconhece este nome.
pub const ICON: &str = "ilha-tray-symbolic";
pub const ICON_SVG: &[u8] = include_bytes!("../assets/icons/ilha-tray-symbolic.svg");

/// Tipo dos dados de arrastar arquivos.
pub const URI_LIST: &str = "text/uri-list";
const STORE: &str = ".cache/ilha/bandeja";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tray {
    pub items: Vec<PathBuf>,
}

impl Tray {
    /// Lê a lista salva, sem os arquivos que não existem mais.
    pub fn load() -> Self {
        let mut tray = Tray {
            items: store()
                .and_then(|p| std::fs::read_to_string(p).ok())
                .unwrap_or_default()
                .lines()
                .filter(|l| !l.is_empty())
                .map(PathBuf::from)
                .collect(),
        };
        tray.prune();
        tray
    }

    pub fn save(&self) {
        let Some(path) = store() else {
            return;
        };
        let text: String = self
            .items
            .iter()
            .filter_map(|p| p.to_str())
            .filter(|p| !p.contains('\n'))
            .map(|p| format!("{p}\n"))
            .collect();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(err) = std::fs::write(&path, text) {
            tracing::warn!(%err, "não consegui salvar a bandeja");
        }
    }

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

fn store() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| Path::new(&h).join(STORE))
}

/// Caminhos de um `text/uri-list` (só `file://`; linhas com `#` são
/// comentários).
pub fn parse_uri_list(data: &[u8]) -> Vec<PathBuf> {
    String::from_utf8_lossy(data)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.strip_prefix("file://"))
        // `file://host/caminho`: só o host local (vazio ou localhost).
        .filter_map(|l| l.strip_prefix("localhost").or(Some(l)))
        .filter(|l| l.starts_with('/'))
        .filter_map(|l| percent_decode(l).map(PathBuf::from))
        .collect()
}

/// `text/uri-list` com os caminhos.
pub fn to_uri_list(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .filter_map(|p| p.to_str())
        .map(|p| format!("file://{}\r\n", percent_encode(p)))
        .collect()
}

fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = s.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Nome de ícone do tema pelo tipo do arquivo (pela extensão).
pub fn icon_name(path: &Path) -> &'static str {
    if path.is_dir() {
        return "folder";
    }
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "pdf" => "application-pdf",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "avif" => "image-x-generic",
        "mp3" | "flac" | "ogg" | "wav" | "m4a" | "opus" => "audio-x-generic",
        "mp4" | "mkv" | "webm" | "mov" | "avi" => "video-x-generic",
        "zip" | "tar" | "gz" | "xz" | "zst" | "7z" | "rar" | "deb" => "package-x-generic",
        "txt" | "md" | "log" | "csv" => "text-x-generic",
        "rs" | "py" | "js" | "ts" | "sh" | "json" | "toml" | "html" | "css" | "c" | "h" => {
            "text-x-script"
        }
        "doc" | "docx" | "odt" => "x-office-document",
        "xls" | "xlsx" | "ods" => "x-office-spreadsheet",
        "ppt" | "pptx" | "odp" => "x-office-presentation",
        _ => "text-x-generic",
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

/// Conteúdo de um arrasto para fora da bandeja.
#[derive(Debug, Clone)]
pub struct DragFiles(pub String);

impl AsMimeTypes for DragFiles {
    fn available(&self) -> Cow<'static, [String]> {
        Cow::Owned(vec![URI_LIST.to_owned()])
    }

    fn as_bytes(&self, mime_type: &str) -> Option<Cow<'static, [u8]>> {
        (mime_type == URI_LIST).then(|| Cow::Owned(self.0.clone().into_bytes()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_uri_lists() {
        let data = b"# comentario\r\nfile:///home/x/Meu%20Arquivo%C3%A7.txt\r\nfile://localhost/tmp/a\r\nhttps://exemplo.com/b\r\n";
        assert_eq!(
            parse_uri_list(data),
            [
                PathBuf::from("/home/x/Meu Arquivoç.txt"),
                PathBuf::from("/tmp/a")
            ]
        );
    }

    #[test]
    fn uri_list_round_trips() {
        let paths = vec![PathBuf::from("/home/x/Ação & cia #1.pdf")];
        assert_eq!(parse_uri_list(to_uri_list(&paths).as_bytes()), paths);
    }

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
