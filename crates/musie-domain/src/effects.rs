use serde::{Deserialize, Serialize};

/// Ganho máximo de cada banda do equalizador, em decibéis, para mais ou para menos.
pub const EQUALIZER_RANGE: f32 = 12.0;
/// Intervalo entre as repetições do eco, em segundos.
pub const ECHO_RANGE: (f32, f32) = (0.08, 0.8);

/// Efeitos de uma faixa, na ordem em que são aplicados.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Effects {
    pub equalizer: Equalizer,
    pub compressor: Amount,
    pub echo: Echo,
    pub reverb: Amount,
}

/// Ganhos em decibéis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Equalizer {
    pub on: bool,
    pub low: f32,
    pub mid: f32,
    pub high: f32,
}

/// Efeito com um único controle, de 0 a 1.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Amount {
    pub on: bool,
    pub amount: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Echo {
    pub on: bool,
    pub amount: f32,
    /// Em segundos.
    pub time: f32,
}

impl Default for Amount {
    fn default() -> Self {
        Self {
            on: false,
            amount: 0.4,
        }
    }
}

impl Default for Echo {
    fn default() -> Self {
        Self {
            on: false,
            amount: 0.4,
            time: 0.35,
        }
    }
}

impl Effects {
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        let normal = Self::default();
        let fix = |value: &mut f32, fallback: f32, low: f32, high: f32| {
            let finite = if value.is_finite() { *value } else { fallback };
            *value = finite.clamp(low, high);
        };
        let Equalizer { low, mid, high, .. } = &mut self.equalizer;
        for gain in [low, mid, high] {
            fix(gain, 0.0, -EQUALIZER_RANGE, EQUALIZER_RANGE);
        }
        fix(
            &mut self.compressor.amount,
            normal.compressor.amount,
            0.0,
            1.0,
        );
        fix(&mut self.reverb.amount, normal.reverb.amount, 0.0, 1.0);
        fix(&mut self.echo.amount, normal.echo.amount, 0.0, 1.0);
        fix(
            &mut self.echo.time,
            normal.echo.time,
            ECHO_RANGE.0,
            ECHO_RANGE.1,
        );
        self
    }
}
