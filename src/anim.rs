//! Animações da ilha: mola para o tamanho, fade para o conteúdo.

use std::time::Instant;

/// Rigidez e amortecimento da mola. Razão de amortecimento ≈ 0.78:
/// passa um pouco do alvo e volta, como a ilha do iPhone.
const STIFFNESS: f32 = 320.0;
const DAMPING: f32 = 28.0;
/// Passo fixo da integração; quadros longos são divididos em vários passos.
const SUBSTEP: f32 = 1.0 / 240.0;
const FADE_SECS: f32 = 0.18;

#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pub value: f32,
    velocity: f32,
    target: f32,
}

impl Spring {
    pub fn new(value: f32) -> Self {
        Self {
            value,
            velocity: 0.0,
            target: value,
        }
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    pub fn settled(&self) -> bool {
        self.value == self.target && self.velocity == 0.0
    }

    fn step(&mut self, dt: f32) {
        let mut left = dt;
        while left > 0.0 {
            let h = left.min(SUBSTEP);
            let accel = -STIFFNESS * (self.value - self.target) - DAMPING * self.velocity;
            self.velocity += accel * h;
            self.value += self.velocity * h;
            left -= h;
        }
        if (self.value - self.target).abs() < 0.3 && self.velocity.abs() < 4.0 {
            self.value = self.target;
            self.velocity = 0.0;
        }
    }
}

/// Tamanho da ilha (duas molas) + opacidade do conteúdo.
pub struct IslandAnim {
    pub w: Spring,
    pub h: Spring,
    /// 0 = conteúdo invisível, 1 = totalmente visível.
    pub fade: f32,
    last_frame: Option<Instant>,
}

impl IslandAnim {
    pub fn new((w, h): (f32, f32)) -> Self {
        Self {
            w: Spring::new(w),
            h: Spring::new(h),
            fade: 1.0,
            last_frame: None,
        }
    }

    pub fn running(&self) -> bool {
        !self.w.settled() || !self.h.settled() || self.fade < 1.0
    }

    pub fn set_target(&mut self, (w, h): (f32, f32)) {
        self.w.set_target(w);
        self.h.set_target(h);
    }

    /// Reinicia o fade quando o conteúdo mostrado muda.
    pub fn restart_fade(&mut self) {
        self.fade = 0.0;
    }

    pub fn step(&mut self, now: Instant) {
        // Primeiro quadro após repouso: assume 1 quadro a 60 Hz.
        let dt = self.last_frame.map_or(1.0 / 60.0, |t| {
            now.duration_since(t).as_secs_f32().min(0.05)
        });
        self.last_frame = Some(now);

        self.w.step(dt);
        self.h.step(dt);
        self.fade = (self.fade + dt / FADE_SECS).min(1.0);

        if !self.running() {
            self.last_frame = None;
        }
    }

    /// Tamanho em pixels inteiros; largura par para o centro não cair
    /// em meio pixel (era isso que fazia o texto tremer).
    pub fn size(&self) -> (f32, f32) {
        let w = (self.w.value / 2.0).round() * 2.0;
        // Altura pode chegar a 0 (modo escondido); a mola pode passar do alvo.
        (w.max(2.0), self.h.value.round().max(0.0))
    }
}

pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
