use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Debug, Default)]
pub struct CooldownTracker {
    last_fired: HashMap<String, Instant>,
}

impl CooldownTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn check_and_mark(&mut self, key: &str, cd: Duration, now: Instant) -> bool {
        if let Some(prev) = self.last_fired.get(key) {
            if now.duration_since(*prev) < cd {
                return false;
            }
        }
        self.last_fired.insert(key.to_string(), now);
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PetMapperInput {
    pub cpu_percent: f32,
}

/// Declarative + hysteresis mapper from system/module signals to semantic pet mood.
///
/// Rules (Phase 0):
/// - CPU > 80% sustained for >= 3s => `"working"`
/// - CPU < 50% sustained for >= 10s => `"idle"`
/// - While in between (50%..=80%), holds the current state and resets opposite timers.
#[derive(Debug, Clone)]
pub struct PetStateMapper {
    current_mood: String,
    high_cpu_since: Option<Instant>,
    low_cpu_since: Option<Instant>,
    high_threshold: f32,
    low_threshold: f32,
    enter_working_delay: Duration,
    exit_working_delay: Duration,
}

impl Default for PetStateMapper {
    fn default() -> Self {
        Self::new(
            80.0,
            50.0,
            Duration::from_secs(3),
            Duration::from_secs(10),
        )
    }
}

impl PetStateMapper {
    pub fn new(
        high_threshold: f32,
        low_threshold: f32,
        enter_working_delay: Duration,
        exit_working_delay: Duration,
    ) -> Self {
        Self {
            current_mood: "idle".to_string(),
            high_cpu_since: None,
            low_cpu_since: None,
            high_threshold,
            low_threshold,
            enter_working_delay,
            exit_working_delay,
        }
    }

    pub fn current_mood(&self) -> &str {
        &self.current_mood
    }

    /// Force reset to `idle` (for instance when `sysinfo` module is disabled).
    pub fn reset_to_idle(&mut self) -> Option<String> {
        self.high_cpu_since = None;
        self.low_cpu_since = None;
        if self.current_mood != "idle" {
            self.current_mood = "idle".to_string();
            Some("idle".to_string())
        } else {
            None
        }
    }

    /// Feed a sample at `now`. Returns `Some(new_mood)` only on state transitions.
    pub fn evaluate_at(&mut self, input: PetMapperInput, now: Instant) -> Option<String> {
        let cpu = input.cpu_percent;
        if self.current_mood == "idle" {
            self.low_cpu_since = None;
            if cpu > self.high_threshold {
                let since = *self.high_cpu_since.get_or_insert(now);
                if now.duration_since(since) >= self.enter_working_delay {
                    self.current_mood = "working".to_string();
                    self.high_cpu_since = None;
                    return Some("working".to_string());
                }
            } else {
                self.high_cpu_since = None;
            }
        } else if self.current_mood == "working" {
            self.high_cpu_since = None;
            if cpu < self.low_threshold {
                let since = *self.low_cpu_since.get_or_insert(now);
                if now.duration_since(since) >= self.exit_working_delay {
                    self.current_mood = "idle".to_string();
                    self.low_cpu_since = None;
                    return Some("idle".to_string());
                }
            } else {
                self.low_cpu_since = None;
            }
        }
        None
    }
}

/// Multi-module signal aggregator that resolves the pet's base mood without
/// allowing modules to fight over `PetMoodChanged`.
///
/// Priority:
/// `dnd_sleep` ("sleeping") > `agent_mood` > `focus_active` / `cpu_working` ("working")
/// > `media_music_playing` ("humming") > `media_other_playing` ("listening")
/// > `low_battery` ("drowsy") > `night_sleep` ("sleeping") > `idle_bored` ("bored") > "idle".
#[derive(Debug, Clone, Default)]
pub struct PetSignalCoordinator {
    pub cpu_mapper: PetStateMapper,
    pub dnd_sleep: bool,
    pub agent_mood: Option<String>,
    pub focus_active: bool,
    pub media_music_playing: bool,
    pub media_other_playing: bool,
    pub low_battery: bool,
    pub night_sleep: bool,
    pub idle_bored: bool,
    effective_mood: String,
}

impl PetSignalCoordinator {
    pub fn new() -> Self {
        Self {
            cpu_mapper: PetStateMapper::default(),
            dnd_sleep: false,
            agent_mood: None,
            focus_active: false,
            media_music_playing: false,
            media_other_playing: false,
            low_battery: false,
            night_sleep: false,
            idle_bored: false,
            effective_mood: "idle".to_string(),
        }
    }

    pub fn effective_mood(&self) -> &str {
        &self.effective_mood
    }

    pub fn resolve(&mut self) -> Option<String> {
        let next = if self.dnd_sleep {
            "sleeping"
        } else if let Some(ref agent_m) = self.agent_mood {
            agent_m.as_str()
        } else if self.focus_active || self.cpu_mapper.current_mood() == "working" {
            "working"
        } else if self.media_music_playing {
            "humming"
        } else if self.media_other_playing {
            "listening"
        } else if self.low_battery {
            "drowsy"
        } else if self.night_sleep {
            "sleeping"
        } else if self.idle_bored {
            "bored"
        } else {
            "idle"
        };
        if next != self.effective_mood {
            self.effective_mood = next.to_string();
            Some(self.effective_mood.clone())
        } else {
            None
        }
    }

    pub fn update_cpu(&mut self, cpu_percent: f32, now: Instant) -> Option<String> {
        self.cpu_mapper
            .evaluate_at(PetMapperInput { cpu_percent }, now);
        self.resolve()
    }

    pub fn reset_cpu(&mut self) -> Option<String> {
        self.cpu_mapper.reset_to_idle();
        self.resolve()
    }

    pub fn set_dnd_sleep(&mut self, sleep: bool) -> Option<String> {
        self.dnd_sleep = sleep;
        self.resolve()
    }

    pub fn set_agent_mood(&mut self, mood: Option<&str>) -> Option<String> {
        self.agent_mood = mood.map(|s| s.to_string());
        self.resolve()
    }

    pub fn set_focus_active(&mut self, active: bool) -> Option<String> {
        self.focus_active = active;
        self.resolve()
    }

    pub fn set_media_playing(&mut self, playing: bool) -> Option<String> {
        self.set_media_state(playing, true)
    }

    pub fn set_media_state(&mut self, playing: bool, is_music: bool) -> Option<String> {
        self.media_music_playing = playing && is_music;
        self.media_other_playing = playing && !is_music;
        self.resolve()
    }

    pub fn set_low_battery(&mut self, low: bool) -> Option<String> {
        self.low_battery = low;
        self.resolve()
    }

    pub fn set_night_sleep(&mut self, sleep: bool) -> Option<String> {
        self.night_sleep = sleep;
        self.resolve()
    }

    pub fn set_idle_bored(&mut self, bored: bool) -> Option<String> {
        self.idle_bored = bored;
        self.resolve()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hysteresis_requires_sustained_thresholds() {
        let mut mapper = PetStateMapper::default();
        let t0 = Instant::now();

        // Spike at t0 does not immediately switch.
        assert_eq!(mapper.evaluate_at(PetMapperInput { cpu_percent: 90.0 }, t0), None);
        assert_eq!(mapper.current_mood(), "idle");

        // At t0 + 2s still idle.
        assert_eq!(
            mapper.evaluate_at(PetMapperInput { cpu_percent: 85.0 }, t0 + Duration::from_secs(2)),
            None
        );

        // Brief drop resets timer.
        assert_eq!(
            mapper.evaluate_at(PetMapperInput { cpu_percent: 70.0 }, t0 + Duration::from_millis(2500)),
            None
        );

        // New sustained high from t1 = t0 + 3s -> enters working at t1 + 3s.
        let t1 = t0 + Duration::from_secs(3);
        assert_eq!(mapper.evaluate_at(PetMapperInput { cpu_percent: 82.0 }, t1), None);
        assert_eq!(
            mapper.evaluate_at(PetMapperInput { cpu_percent: 88.0 }, t1 + Duration::from_secs(3)),
            Some("working".to_string())
        );
        assert_eq!(mapper.current_mood(), "working");

        // Mid-range CPU (60%) keeps working.
        assert_eq!(
            mapper.evaluate_at(PetMapperInput { cpu_percent: 60.0 }, t1 + Duration::from_secs(15)),
            None
        );
        assert_eq!(mapper.current_mood(), "working");

        // Low CPU (<50%) must last 10s to return to idle.
        let t2 = t1 + Duration::from_secs(16);
        assert_eq!(mapper.evaluate_at(PetMapperInput { cpu_percent: 30.0 }, t2), None);
        assert_eq!(
            mapper.evaluate_at(PetMapperInput { cpu_percent: 25.0 }, t2 + Duration::from_secs(9)),
            None
        );
        assert_eq!(
            mapper.evaluate_at(PetMapperInput { cpu_percent: 20.0 }, t2 + Duration::from_secs(10)),
            Some("idle".to_string())
        );
        assert_eq!(mapper.current_mood(), "idle");
    }

    #[test]
    fn coordinator_resolves_priority_cleanly() {
        let mut coord = PetSignalCoordinator::new();
        assert_eq!(coord.effective_mood(), "idle");
        assert_eq!(coord.set_idle_bored(true), Some("bored".to_string()));
        assert_eq!(coord.set_night_sleep(true), Some("sleeping".to_string()));
        assert_eq!(coord.set_low_battery(true), Some("drowsy".to_string()));
        assert_eq!(coord.set_media_state(true, false), Some("listening".to_string()));
        assert_eq!(coord.set_media_state(true, true), Some("humming".to_string()));
        assert_eq!(coord.set_focus_active(true), Some("working".to_string()));
        assert_eq!(coord.set_dnd_sleep(true), Some("sleeping".to_string()));
        assert_eq!(coord.set_dnd_sleep(false), Some("working".to_string()));
        assert_eq!(coord.set_focus_active(false), Some("humming".to_string()));
        assert_eq!(coord.set_media_state(false, false), Some("drowsy".to_string()));
        assert_eq!(coord.set_low_battery(false), Some("sleeping".to_string()));
        assert_eq!(coord.set_night_sleep(false), Some("bored".to_string()));
        assert_eq!(coord.set_idle_bored(false), Some("idle".to_string()));
    }

    #[test]
    fn agent_mood_overrides_focus_and_restores_cleanly() {
        let mut coord = PetSignalCoordinator::new();
        assert_eq!(coord.set_focus_active(true), Some("working".to_string()));
        assert_eq!(coord.set_agent_mood(Some("thinking")), Some("thinking".to_string()));
        assert_eq!(coord.set_agent_mood(Some("notifying")), Some("notifying".to_string()));
        assert_eq!(coord.set_dnd_sleep(true), Some("sleeping".to_string()));
        assert_eq!(coord.set_dnd_sleep(false), Some("notifying".to_string()));
        assert_eq!(coord.set_agent_mood(None), Some("working".to_string()));
        assert_eq!(coord.set_focus_active(false), Some("idle".to_string()));
    }

    #[test]
    fn cooldown_tracker_enforces_interval() {
        let mut tracker = CooldownTracker::new();
        let t0 = Instant::now();
        assert!(tracker.check_and_mark("k", Duration::from_secs(10), t0));
        assert!(!tracker.check_and_mark("k", Duration::from_secs(10), t0 + Duration::from_secs(5)));
        assert!(tracker.check_and_mark("k", Duration::from_secs(10), t0 + Duration::from_secs(10)));
    }
}
