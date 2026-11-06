//! Animações da ilha: mola para o tamanho, crossfade para o conteúdo.

use std::time::Instant;

/// Passo fixo da integração; quadros longos são divididos em vários passos.
const SUBSTEP: f32 = 1.0 / 240.0;
/// O conteúdo novo entra devagar; o antigo sai mais rápido para não
/// disputar espaço com o novo.
const FADE_IN_SECS: f32 = 0.42;
const FADE_OUT_SECS: f32 = 0.22;
/// Escala da mola do hover (ver `IslandAnim::hover`).
const HOVER_SPAN: f32 = 100.0;

/// Rigidez e amortecimento de uma mola.
#[derive(Debug, Clone, Copy)]
pub struct Motion {
    stiffness: f32,
    damping: f32,
}

impl Motion {
    /// Razão de amortecimento ≈ 0.8: passa um pouco do alvo e volta, como a
    /// ilha do iPhone. Usada ao abrir/fechar com o mouse.
    pub const SNAPPY: Motion = Motion {
        stiffness: 190.0,
        damping: 22.0,
    };
    /// Criticamente amortecida, mais lenta e sem passar do alvo. Usada nas
    /// trocas sozinhas (relógio ↔ mídia ↔ aviso ↔ escondida), que não são
    /// resposta a um gesto e ficavam secas com a mola rápida.
    pub const SOFT: Motion = Motion {
        stiffness: 75.0,
        damping: 17.0,
    };
    /// Hover na ilha fechada: crescimento curto, com um balanço leve
    /// (razão ≈ 0.85), mais macio que abrir.
    pub const HOVER: Motion = Motion {
        stiffness: 160.0,
        damping: 21.5,
    };
}

#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pub value: f32,
    velocity: f32,
    target: f32,
    motion: Motion,
}

impl Spring {
    pub fn new(value: f32) -> Self {
        Self {
            value,
            velocity: 0.0,
            target: value,
            motion: Motion::SNAPPY,
        }
    }

    pub fn set_target(&mut self, target: f32, motion: Motion) {
        self.target = target;
        self.motion = motion;
    }

    pub fn settled(&self) -> bool {
        self.value == self.target && self.velocity == 0.0
    }

    fn step(&mut self, dt: f32) {
        let Motion { stiffness, damping } = self.motion;
        let mut left = dt;
        while left > 0.0 {
            let h = left.min(SUBSTEP);
            let accel = -stiffness * (self.value - self.target) - damping * self.velocity;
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

/// Tamanho da ilha (duas molas) + opacidade do conteúdo que entra e do que sai.
pub struct IslandAnim {
    pub w: Spring,
    pub h: Spring,
    /// Mouse sobre a ilha fechada: 0 a `HOVER_SPAN` (escala em "pixels"
    /// para a mola parar no mesmo limiar das outras), com o mesmo balanço.
    hover: Spring,
    /// Progresso linear do conteúdo novo: 0 = invisível, 1 = visível.
    fade_in: f32,
    /// Progresso linear do conteúdo antigo: 1 = visível, 0 = sumiu.
    fade_out: f32,
    last_frame: Option<Instant>,
}

impl IslandAnim {
    pub fn new((w, h): (f32, f32)) -> Self {
        Self {
            w: Spring::new(w),
            h: Spring::new(h),
            hover: Spring::new(0.0),
            fade_in: 1.0,
            fade_out: 0.0,
            last_frame: None,
        }
    }

    pub fn running(&self) -> bool {
        !self.w.settled()
            || !self.h.settled()
            || !self.hover.settled()
            || self.fade_in < 1.0
            || self.fade_out > 0.0
    }

    pub fn set_hover(&mut self, on: bool) {
        self.hover
            .set_target(if on { HOVER_SPAN } else { 0.0 }, Motion::HOVER);
    }

    /// Progresso do hover: 0 = normal, 1 = crescida (passa um pouco no
    /// balanço da mola).
    pub fn hover(&self) -> f32 {
        (self.hover.value / HOVER_SPAN).max(0.0)
    }

    pub fn set_target(&mut self, (w, h): (f32, f32), motion: Motion) {
        self.w.set_target(w, motion);
        self.h.set_target(h, motion);
    }

    /// Começa o crossfade: o conteúdo atual passa a ser o "antigo".
    pub fn restart_fade(&mut self) {
        self.fade_in = 0.0;
        self.fade_out = 1.0;
    }

    /// Opacidade do conteúdo novo, com easing.
    pub fn fade_in(&self) -> f32 {
        smootherstep(self.fade_in)
    }

    /// Opacidade do conteúdo antigo, com easing.
    pub fn fade_out(&self) -> f32 {
        smootherstep(self.fade_out)
    }

    pub fn step(&mut self, now: Instant) {
        // Primeiro quadro após repouso: assume 1 quadro a 60 Hz.
        let dt = self.last_frame.map_or(1.0 / 60.0, |t| {
            now.duration_since(t).as_secs_f32().min(0.05)
        });
        self.last_frame = Some(now);

        self.w.step(dt);
        self.h.step(dt);
        self.hover.step(dt);
        self.fade_in = (self.fade_in + dt / FADE_IN_SECS).min(1.0);
        self.fade_out = (self.fade_out - dt / FADE_OUT_SECS).max(0.0);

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

/// Easing de quinta ordem: começa e termina com velocidade e aceleração
/// zero, mais macio que o `smoothstep` nas pontas.
fn smootherstep(x: f32) -> f32 {
    let t = x.clamp(0.0, 1.0);
    // Em f32 o polinômio passa de 1 perto do fim (1.0000001), e o tiny-skia
    // entra em pânico com alpha acima de 1.
    (t * t * t * (t * (t * 6.0 - 15.0) + 10.0)).min(1.0)
}
