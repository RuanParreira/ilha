//! Timer e pomodoro: contagem regressiva na ilha.
//!
//! O fim é guardado como hora de parede (`SystemTime`): o relógio monotônico
//! para durante a suspensão e o timer terminaria atrasado.

use std::f32::consts::{FRAC_PI_2, TAU};
use std::time::{Duration, SystemTime};

use cosmic::iced::widget::canvas::{self, Frame, Geometry, LineCap, Path, Stroke, path};
use cosmic::iced::{Color, Point, Radians, Rectangle, mouse};
use cosmic::{Renderer, Theme};

pub const POMODORO_FOCUS: Duration = Duration::from_secs(25 * 60);
pub const POMODORO_BREAK: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// Timer simples.
    Plain,
    /// Pomodoro, foco: ao terminar, a pausa começa sozinha.
    Focus,
    /// Pomodoro, pausa.
    Break,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Running { ends: SystemTime },
    Paused { left: Duration },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Timer {
    pub kind: Kind,
    pub total: Duration,
    state: State,
}

impl Timer {
    pub fn start(kind: Kind, total: Duration, now: SystemTime) -> Self {
        Self {
            kind,
            total,
            state: State::Running { ends: now + total },
        }
    }

    pub fn left(&self, now: SystemTime) -> Duration {
        match self.state {
            State::Running { ends } => ends.duration_since(now).unwrap_or(Duration::ZERO),
            State::Paused { left } => left,
        }
    }

    /// Fração que ainda falta (1 no começo, 0 no fim).
    pub fn fraction_left(&self, now: SystemTime) -> f32 {
        if self.total.is_zero() {
            return 0.0;
        }
        (self.left(now).as_secs_f32() / self.total.as_secs_f32()).clamp(0.0, 1.0)
    }

    pub fn paused(&self) -> bool {
        matches!(self.state, State::Paused { .. })
    }

    /// Pausa ou retoma.
    pub fn toggle(&mut self, now: SystemTime) {
        self.state = match self.state {
            State::Running { .. } => State::Paused {
                left: self.left(now),
            },
            State::Paused { left } => State::Running { ends: now + left },
        };
    }

    pub fn done(&self, now: SystemTime) -> bool {
        !self.paused() && self.left(now).is_zero()
    }

    /// O que vem depois de terminar: a pausa, depois do foco do pomodoro.
    pub fn next(&self, now: SystemTime) -> Option<Timer> {
        (self.kind == Kind::Focus).then(|| Timer::start(Kind::Break, POMODORO_BREAK, now))
    }
}

/// "24:13" (arredondado para cima: mostra 0:00 só no fim), "1:02:03" com
/// uma hora ou mais.
pub fn fmt(left: Duration) -> String {
    let secs = left.as_millis().div_ceil(1000) as u64;
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Aro de progresso: trilho inteiro e, por cima, o que falta, a partir do
/// topo no sentido horário.
#[derive(Debug, Clone, Copy)]
pub struct Ring {
    pub fraction: f32,
    pub color: Color,
    pub track: Color,
    pub width: f32,
}

impl<Message> canvas::Program<Message, Theme, Renderer> for Ring {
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
        let center = Point::new(bounds.width / 2.0, bounds.height / 2.0);
        let radius = bounds.width.min(bounds.height) / 2.0 - self.width / 2.0;
        let stroke = |color| {
            Stroke::default()
                .with_color(color)
                .with_width(self.width)
                .with_line_cap(LineCap::Round)
        };
        frame.stroke(&Path::circle(center, radius), stroke(self.track));
        if self.fraction > 0.0 {
            let arc = Path::new(|b: &mut path::Builder| {
                b.arc(path::Arc {
                    center,
                    radius,
                    start_angle: Radians(-FRAC_PI_2),
                    end_angle: Radians(-FRAC_PI_2 + TAU * self.fraction.min(1.0)),
                });
            });
            frame.stroke(&arc, stroke(self.color));
        }
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: SystemTime = SystemTime::UNIX_EPOCH;

    #[test]
    fn counts_down_pauses_and_resumes() {
        let mut t = Timer::start(Kind::Plain, Duration::from_secs(60), T0);
        let at = |s| T0 + Duration::from_secs(s);
        assert_eq!(t.left(at(15)), Duration::from_secs(45));
        assert_eq!(t.fraction_left(at(15)), 0.75);
        t.toggle(at(15));
        assert!(t.paused());
        // Pausado, o tempo não corre.
        assert_eq!(t.left(at(100)), Duration::from_secs(45));
        assert!(!t.done(at(1000)));
        t.toggle(at(100));
        assert_eq!(t.left(at(130)), Duration::from_secs(15));
        assert!(t.done(at(145)));
        assert!(t.next(at(145)).is_none());
    }

    #[test]
    fn pomodoro_focus_is_followed_by_a_break() {
        let t = Timer::start(Kind::Focus, POMODORO_FOCUS, T0);
        let end = T0 + POMODORO_FOCUS;
        let b = t.next(end).unwrap();
        assert_eq!(b.kind, Kind::Break);
        assert_eq!(b.left(end), POMODORO_BREAK);
        assert!(b.next(end + POMODORO_BREAK).is_none());
    }

    #[test]
    fn formats_rounding_up() {
        assert_eq!(fmt(Duration::from_millis(1_453_400)), "24:14");
        assert_eq!(fmt(Duration::from_secs(25 * 60)), "25:00");
        assert_eq!(fmt(Duration::from_millis(200)), "0:01");
        assert_eq!(fmt(Duration::ZERO), "0:00");
        assert_eq!(fmt(Duration::from_secs(3723)), "1:02:03");
    }
}
