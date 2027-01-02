//! Procedural in-game sound effects (issue #51).
//!
//! Consistent with the rest of the project (no external asset files), all
//! sound effects are synthesized in pure Rust once at startup into mono
//! 44.1 kHz PCM buffers and registered with Bevy via [`AddAudioSource`].
//! Every playback spawns a one-shot [`AudioPlayer`] with
//! [`PlaybackSettings::DESPAWN`] so finished entities clean up automatically.

use std::num::NonZero;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use bevy::audio::{AddAudioSource, ChannelCount, Decodable, Sample, SampleRate, Source, Volume};
use bevy::prelude::*;

use super::terrain::noise::Rng;

pub const SAMPLE_RATE: u32 = 44_100;

/// Monotonic sequence for subtle pitch variation on repeated weapon fire.
static SFX_SEQUENCE: AtomicU64 = AtomicU64::new(1);

/// In-memory mono PCM audio buffer registered as a Bevy `Asset`.
#[derive(Asset, Debug, Clone, TypePath)]
pub struct PcmSound {
    pub samples: Arc<[f32]>,
    pub sample_rate: u32,
}

impl PcmSound {
    pub fn new(mut samples: Vec<f32>, sample_rate: u32) -> Self {
        // Guarantee a tiny click-free fade-out at the end and clamp peak.
        let fade = (sample_rate as usize / 300).min(samples.len());
        let len = samples.len();
        for (i, s) in samples[len - fade..].iter_mut().enumerate() {
            let k = 1.0 - (i as f32 / fade.max(1) as f32);
            *s *= k;
        }
        let peak = samples.iter().fold(0.0f32, |m, &s| m.max(s.abs()));
        if peak > 0.95 {
            let gain = 0.95 / peak;
            for s in &mut samples {
                *s *= gain;
            }
        }
        Self {
            samples: samples.into(),
            sample_rate,
        }
    }
}

/// Iterator adapter implementing [`rodio::Source`] (re-exported as [`bevy::audio::Source`]).
pub struct PcmCursor {
    samples: Arc<[f32]>,
    pos: usize,
    sample_rate: u32,
}

impl Iterator for PcmCursor {
    type Item = Sample;

    fn next(&mut self) -> Option<Self::Item> {
        let sample = *self.samples.get(self.pos)?;
        self.pos += 1;
        Some(sample)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.samples.len().saturating_sub(self.pos);
        (remaining, Some(remaining))
    }
}

impl Source for PcmCursor {
    fn current_span_len(&self) -> Option<usize> {
        if self.pos >= self.samples.len() {
            Some(0)
        } else {
            Some(self.samples.len().saturating_sub(self.pos))
        }
    }

    fn channels(&self) -> ChannelCount {
        NonZero::new(1).expect("mono channel count is non-zero")
    }

    fn sample_rate(&self) -> SampleRate {
        NonZero::new(self.sample_rate.max(1)).expect("sample rate is non-zero")
    }

    fn total_duration(&self) -> Option<Duration> {
        Some(Duration::from_secs_f64(
            self.samples.len() as f64 / self.sample_rate.max(1) as f64,
        ))
    }
}

impl Decodable for PcmSound {
    type Decoder = PcmCursor;

    fn decoder(&self) -> Self::Decoder {
        PcmCursor {
            samples: self.samples.clone(),
            pos: 0,
            sample_rate: self.sample_rate,
        }
    }
}

/// Semantic sound effect trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sfx {
    FireInfantry,
    FireMortar,
    FireArtillery,
    FireEnemy,
    SelectUnit,
    DialogOpen,
    ResearchStart,
    ProduceUnit,
}

/// Shared handles for all synthesized in-game sound effects.
#[derive(Resource, Default)]
pub struct GameSounds {
    pub fire_infantry: Handle<PcmSound>,
    pub fire_mortar: Handle<PcmSound>,
    pub fire_artillery: Handle<PcmSound>,
    pub fire_enemy: Handle<PcmSound>,
    pub select_unit: Handle<PcmSound>,
    pub dialog_open: Handle<PcmSound>,
    pub research_start: Handle<PcmSound>,
    pub produce_unit: Handle<PcmSound>,
}

/// Register the custom PCM audio source and synthesize all game sounds once.
pub struct GameAudioPlugin;

impl Plugin for GameAudioPlugin {
    fn build(&self, app: &mut App) {
        app.add_audio_source::<PcmSound>()
            .init_resource::<GameSounds>()
            .add_systems(Startup, build_sounds);
    }
}

pub fn build_sounds(mut sounds: ResMut<GameSounds>, mut assets: ResMut<Assets<PcmSound>>) {
    *sounds = GameSounds {
        fire_infantry: assets.add(PcmSound::new(synth_infantry_fire(), SAMPLE_RATE)),
        fire_mortar: assets.add(PcmSound::new(synth_mortar_fire(), SAMPLE_RATE)),
        fire_artillery: assets.add(PcmSound::new(synth_artillery_fire(), SAMPLE_RATE)),
        fire_enemy: assets.add(PcmSound::new(synth_enemy_fire(), SAMPLE_RATE)),
        select_unit: assets.add(PcmSound::new(synth_select_unit(), SAMPLE_RATE)),
        dialog_open: assets.add(PcmSound::new(synth_dialog_open(), SAMPLE_RATE)),
        research_start: assets.add(PcmSound::new(synth_research_start(), SAMPLE_RATE)),
        produce_unit: assets.add(PcmSound::new(synth_produce_unit(), SAMPLE_RATE)),
    };
}

/// Play a one-shot sound effect. Weapon fire gets subtle pitch jitter so
/// sustained engagements sound natural instead of mechanical.
pub fn play(commands: &mut Commands, sounds: &GameSounds, sfx: Sfx) {
    let (handle, volume, pitch_jitter) = match sfx {
        Sfx::FireInfantry => (&sounds.fire_infantry, 0.28, 0.06),
        Sfx::FireMortar => (&sounds.fire_mortar, 0.42, 0.05),
        Sfx::FireArtillery => (&sounds.fire_artillery, 0.52, 0.04),
        Sfx::FireEnemy => (&sounds.fire_enemy, 0.22, 0.07),
        Sfx::SelectUnit => (&sounds.select_unit, 0.30, 0.0),
        Sfx::DialogOpen => (&sounds.dialog_open, 0.28, 0.0),
        Sfx::ResearchStart => (&sounds.research_start, 0.32, 0.0),
        Sfx::ProduceUnit => (&sounds.produce_unit, 0.34, 0.0),
    };

    let speed = if pitch_jitter > 0.0 {
        let seq = SFX_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let mut rng = Rng::new(seq.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x51a7_50ad_0001);
        1.0 + rng.range(-pitch_jitter, pitch_jitter)
    } else {
        1.0
    };

    commands.spawn((
        AudioPlayer(handle.clone()),
        PlaybackSettings::DESPAWN
            .with_volume(Volume::Linear(volume))
            .with_speed(speed),
    ));
}

// --- DSP synthesis helpers ---

#[inline]
fn noise(rng: &mut Rng) -> f32 {
    rng.range(-1.0, 1.0)
}

#[inline]
fn attack_env(t: f32, attack: f32) -> f32 {
    if attack <= 0.0 {
        1.0
    } else {
        (t / attack).clamp(0.0, 1.0)
    }
}

/// Crisp double-tap rifle crack for friendly infantry squads.
fn synth_infantry_fire() -> Vec<f32> {
    let dur = 0.20;
    let n = (dur * SAMPLE_RATE as f32) as usize;
    let mut out = vec![0.0f32; n];
    let mut rng = Rng::new(0x1f0a_7711);

    for offset_s in [0.0f32, 0.062] {
        let mut lp_body = 0.0f32;
        let mut lp_crack = 0.0f32;
        let mut phase = 0.0f32;
        let start = (offset_s * SAMPLE_RATE as f32) as usize;
        let shot_len = ((0.12 * SAMPLE_RATE as f32) as usize).min(n.saturating_sub(start));
        for i in 0..shot_len {
            let t = i as f32 / SAMPLE_RATE as f32;
            let raw = noise(&mut rng);
            lp_crack += 0.42 * (raw - lp_crack);
            let crack = (raw - lp_crack * 0.55) * attack_env(t, 0.0015) * (-t * 58.0).exp();

            lp_body += 0.11 * (raw - lp_body);
            let freq = 75.0 + 130.0 * (-t * 45.0).exp();
            phase += std::f32::consts::TAU * freq / SAMPLE_RATE as f32;
            let thump =
                (phase.sin() * 0.55 + lp_body * 0.9) * attack_env(t, 0.002) * (-t * 32.0).exp();

            let gain = if offset_s == 0.0 { 1.0 } else { 0.8 };
            out[start + i] += (crack * 0.72 + thump * 0.58) * gain;
        }
    }
    out
}

/// Slightly darker, tighter hostile single crack to distinguish incoming fire.
fn synth_enemy_fire() -> Vec<f32> {
    let dur = 0.15;
    let n = (dur * SAMPLE_RATE as f32) as usize;
    let mut out = vec![0.0f32; n];
    let mut rng = Rng::new(0xe4e3_3211);
    let mut lp = 0.0f32;
    let mut lp_hi = 0.0f32;
    let mut phase = 0.0f32;

    for (i, sample) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let raw = noise(&mut rng);
        lp += 0.16 * (raw - lp);
        lp_hi += 0.34 * (raw - lp_hi);
        let snap = (lp_hi - lp * 0.7) * attack_env(t, 0.002) * (-t * 48.0).exp();

        let freq = 62.0 + 95.0 * (-t * 38.0).exp();
        phase += std::f32::consts::TAU * freq / SAMPLE_RATE as f32;
        let body = (phase.sin() * 0.5 + lp * 0.8) * attack_env(t, 0.003) * (-t * 28.0).exp();

        *sample = snap * 0.68 + body * 0.62;
    }
    out
}

/// Resonant hollow mortar tube launch ("thoomp").
fn synth_mortar_fire() -> Vec<f32> {
    let dur = 0.36;
    let n = (dur * SAMPLE_RATE as f32) as usize;
    let mut out = vec![0.0f32; n];
    let mut rng = Rng::new(0x0a07_7400);
    let mut lp = 0.0f32;
    let mut phase = 0.0f32;

    for (i, sample) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let raw = noise(&mut rng);
        lp += 0.09 * (raw - lp);

        let freq = 64.0 + 190.0 * (-t * 14.0).exp();
        phase += std::f32::consts::TAU * freq / SAMPLE_RATE as f32;
        let tube = (phase.sin() * 0.8 + (phase * 2.0).sin() * 0.18)
            * attack_env(t, 0.006)
            * (-t * 10.5).exp();
        let puff = lp * attack_env(t, 0.005) * (-t * 13.0).exp();

        *sample = (tube * 0.78 + puff * 0.95).tanh();
    }
    out
}

/// Deep booming artillery cannon with sharp crack and rolling rumble tail.
fn synth_artillery_fire() -> Vec<f32> {
    let dur = 0.58;
    let n = (dur * SAMPLE_RATE as f32) as usize;
    let mut out = vec![0.0f32; n];
    let mut rng = Rng::new(0xa471_11e2);
    let mut lp_rumble = 0.0f32;
    let mut lp_mid = 0.0f32;
    let mut phase = 0.0f32;

    for (i, sample) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let raw = noise(&mut rng);
        lp_rumble += 0.045 * (raw - lp_rumble);
        lp_mid += 0.22 * (raw - lp_mid);

        let crack = (raw - lp_mid * 0.3) * attack_env(t, 0.002) * (-t * 34.0).exp();
        let freq = 34.0 + 115.0 * (-t * 11.0).exp();
        phase += std::f32::consts::TAU * freq / SAMPLE_RATE as f32;
        let boom = (phase.sin() * 0.92 + (phase * 1.5).sin() * 0.16)
            * attack_env(t, 0.004)
            * (-t * 6.2).exp();
        let rumble = lp_rumble * 2.2 * attack_env(t, 0.012) * (-t * 4.5).exp();

        *sample = (crack * 0.48 + boom * 0.75 + rumble * 0.7).tanh();
    }
    out
}

/// Crisp modern tactical C2 click-beep when selecting a friendly unit.
fn synth_select_unit() -> Vec<f32> {
    let dur = 0.095;
    let n = (dur * SAMPLE_RATE as f32) as usize;
    let mut out = vec![0.0f32; n];
    let mut rng = Rng::new(0x5e1e_c701);
    let mut phase = 0.0f32;
    let mut lp = 0.0f32;

    for (i, sample) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let raw = noise(&mut rng);
        lp += 0.35 * (raw - lp);
        let click = (raw - lp) * attack_env(t, 0.0008) * (-t * 280.0).exp();

        let freq = if t < 0.036 { 660.0 } else { 880.0 };
        phase += std::f32::consts::TAU * freq / SAMPLE_RATE as f32;
        let tone = (phase.sin() * 0.85 + (phase * 2.0).sin() * 0.1)
            * attack_env(t, 0.003)
            * (-t * 34.0).exp();

        *sample = click * 0.28 + tone * 0.68;
    }
    out
}

/// Smooth command-console chime glide when opening dialogs/modals.
fn synth_dialog_open() -> Vec<f32> {
    let dur = 0.15;
    let n = (dur * SAMPLE_RATE as f32) as usize;
    let mut out = vec![0.0f32; n];
    let mut phase = 0.0f32;
    let mut phase2 = 0.0f32;

    for (i, sample) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let progress = (t / dur).clamp(0.0, 1.0);
        let freq = 350.0 + 230.0 * (1.0 - (1.0 - progress).powi(2));
        phase += std::f32::consts::TAU * freq / SAMPLE_RATE as f32;
        phase2 += std::f32::consts::TAU * (freq * 1.5) / SAMPLE_RATE as f32;

        let env = attack_env(t, 0.007) * (1.0 - progress).powf(1.6);
        *sample = (phase.sin() * 0.72 + phase2.sin() * 0.18) * env;
    }
    out
}

/// Ascending three-note C2 data-link confirmation for starting research.
fn synth_research_start() -> Vec<f32> {
    let dur = 0.28;
    let n = (dur * SAMPLE_RATE as f32) as usize;
    let mut out = vec![0.0f32; n];

    let notes = [(0.0f32, 523.25f32), (0.07, 659.25), (0.14, 783.99)];
    for &(start_s, freq) in &notes {
        let start = (start_s * SAMPLE_RATE as f32) as usize;
        let note_len = ((0.14 * SAMPLE_RATE as f32) as usize).min(n.saturating_sub(start));
        let mut phase = 0.0f32;
        let mut phase_fifth = 0.0f32;
        for i in 0..note_len {
            let t = i as f32 / SAMPLE_RATE as f32;
            phase += std::f32::consts::TAU * freq / SAMPLE_RATE as f32;
            phase_fifth += std::f32::consts::TAU * (freq * 1.5) / SAMPLE_RATE as f32;
            let env = attack_env(t, 0.005) * (-t * 19.0).exp();
            out[start + i] += (phase.sin() * 0.62 + phase_fifth.sin() * 0.14) * env;
        }
    }
    out
}

/// Grounded double-pulse logistics confirmation when ordering unit production.
fn synth_produce_unit() -> Vec<f32> {
    let dur = 0.24;
    let n = (dur * SAMPLE_RATE as f32) as usize;
    let mut out = vec![0.0f32; n];

    let pulses = [(0.0f32, 260.0f32, 0.095f32), (0.09, 390.0, 0.14)];
    for &(start_s, freq, len_s) in &pulses {
        let start = (start_s * SAMPLE_RATE as f32) as usize;
        let pulse_len = ((len_s * SAMPLE_RATE as f32) as usize).min(n.saturating_sub(start));
        let mut phase = 0.0f32;
        for i in 0..pulse_len {
            let t = i as f32 / SAMPLE_RATE as f32;
            phase += std::f32::consts::TAU * freq / SAMPLE_RATE as f32;
            let wave = phase.sin() * 0.68 + (phase * 2.0).sin() * 0.18;
            let env = attack_env(t, 0.004) * (-t * 21.0).exp();
            out[start + i] += wave * env;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthesized_sounds_are_finite_bounded_and_click_free() {
        let clips = [
            ("infantry", synth_infantry_fire()),
            ("enemy", synth_enemy_fire()),
            ("mortar", synth_mortar_fire()),
            ("artillery", synth_artillery_fire()),
            ("select", synth_select_unit()),
            ("dialog", synth_dialog_open()),
            ("research", synth_research_start()),
            ("produce", synth_produce_unit()),
        ];

        for (name, raw) in clips {
            let sound = PcmSound::new(raw, SAMPLE_RATE);
            assert!(!sound.samples.is_empty(), "{name} must have samples");
            let mut max_abs = 0.0f32;
            for &s in sound.samples.iter() {
                assert!(s.is_finite(), "{name} produced non-finite sample");
                assert!(s.abs() <= 0.96, "{name} clipped: {s}");
                max_abs = max_abs.max(s.abs());
            }
            assert!(max_abs > 0.15, "{name} is too quiet: {max_abs}");
            assert!(
                sound.samples.last().copied().unwrap_or(1.0).abs() < 0.02,
                "{name} tail did not fade to zero"
            );

            let cursor = sound.decoder();
            assert_eq!(cursor.channels().get(), 1);
            assert_eq!(cursor.sample_rate().get(), SAMPLE_RATE);
            assert!(cursor.total_duration().is_some());
            assert_eq!(cursor.count(), sound.samples.len());
        }
    }

    #[test]
    fn weapon_durations_scale_with_caliber() {
        let enemy = synth_enemy_fire().len();
        let infantry = synth_infantry_fire().len();
        let mortar = synth_mortar_fire().len();
        let artillery = synth_artillery_fire().len();

        assert!(infantry > enemy);
        assert!(mortar > infantry);
        assert!(artillery > mortar);
    }
}
