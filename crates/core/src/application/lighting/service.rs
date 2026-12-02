use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::Instant;

use crate::application::stored_record::StoredRecord;
use crate::domain::lighting::{
    LightingOverride, LightingPalette, LightingPalettePatch, LightingTarget,
};
use crate::domain::metrics::LightingMetricsDto;
use crate::domain::storage::StorageFault;
use crate::ports::inbound::{LightingControl, LightingOverrideError, LightingPaletteError};
use crate::ports::outbound::StorageFaultSource;
use crate::ports::outbound::{LightingPersistence, LightingStatusSource, RecordError};
use crate::protocol::settings_record::LIGHTING_RECORD_KEY;

#[derive(Debug, Clone, Copy)]
struct StoredOverride {
    target: LightingTarget,
    expires_at: Option<Instant>,
}

struct State {
    palette: StoredRecord<LightingPalette>,
    over: Option<StoredOverride>,
    status: LightingMetricsDto,
}

pub struct LightingService<P> {
    state: Mutex<State>,
    persistence: P,
    notify: Arc<Notify>,
    control_running: bool,
}

impl<P: LightingPersistence> LightingService<P> {
    pub fn new(defaults: LightingPalette, persistence: P) -> Self {
        let palette = StoredRecord::restore(load_valid(&persistence), defaults, defaults);
        if let Some(fault) = palette.fault() {
            tracing::error!(?fault, "lighting palette not loaded, using the defaults");
        }

        Self {
            state: Mutex::new(State {
                palette,
                over: None,
                status: LightingMetricsDto::UNAVAILABLE,
            }),
            persistence,
            notify: Arc::new(Notify::new()),
            control_running: true,
        }
    }

    pub fn with_control_running(mut self, running: bool) -> Self {
        self.control_running = running;
        self
    }

    pub fn change_signal(&self) -> Arc<Notify> {
        Arc::clone(&self.notify)
    }

    pub fn storage_faults(&self) -> Vec<StorageFault> {
        self.lock()
            .palette
            .fault()
            .map(|fault| StorageFault {
                record: LIGHTING_RECORD_KEY,
                fault,
            })
            .into_iter()
            .collect()
    }

    pub fn publish(&self, status: LightingMetricsDto) -> bool {
        let mut state = self.lock();
        let changed = state.status != status;
        state.status = status;
        changed
    }

    pub fn override_expiry(&self) -> Option<Instant> {
        let now = Instant::now();

        self.lock()
            .over
            .and_then(|stored| stored.expires_at)
            .filter(|&at| now < at)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("lighting mutex poisoned")
    }
}

fn live(over: Option<StoredOverride>, now: Instant) -> Option<LightingOverride> {
    let stored = over?;

    let expires_in_s = match stored.expires_at {
        None => None,
        Some(at) if now >= at => return None,
        Some(at) => Some(at.saturating_duration_since(now).as_millis().div_ceil(1000) as u32),
    };

    Some(LightingOverride {
        target: stored.target,
        expires_in_s,
    })
}

fn load_valid(
    persistence: &impl LightingPersistence,
) -> Result<Option<LightingPalette>, RecordError> {
    persistence.load().and_then(|stored| match stored {
        Some(stored) if stored.validate().is_err() => Err(RecordError::Damaged(
            "the stored lighting palette is invalid",
        )),
        other => Ok(other),
    })
}

impl<P: LightingPersistence> StorageFaultSource for LightingService<P> {
    fn storage_faults(&self) -> Vec<StorageFault> {
        Self::storage_faults(self)
    }
}

impl<P: LightingPersistence> LightingControl for LightingService<P> {
    fn set_override(
        &self,
        target: LightingTarget,
        duration_s: Option<u32>,
    ) -> Result<(), LightingOverrideError> {
        if !self.control_running {
            return Err(LightingOverrideError::ControlStopped);
        }
        let expires_at = duration_s.map(|s| Instant::now() + Duration::from_secs(u64::from(s)));
        self.lock().over = Some(StoredOverride { target, expires_at });
        self.notify.notify_one();
        Ok(())
    }

    fn clear_override(&self) {
        self.lock().over = None;
        self.notify.notify_one();
    }

    fn current_override(&self) -> Option<LightingOverride> {
        live(self.lock().over, Instant::now())
    }

    fn palette(&self) -> LightingPalette {
        let mut state = self.lock();
        state
            .palette
            .reread(Instant::now(), || load_valid(&self.persistence));
        *state.palette
    }

    fn apply_palette(
        &self,
        patch: LightingPalettePatch,
    ) -> Result<LightingPalette, LightingPaletteError> {
        let candidate = {
            let mut state = self.lock();
            state.palette.patch(
                || load_valid(&self.persistence),
                |current| patch.merge_onto(*current),
                |next| next.validate().map_err(LightingPaletteError::Invalid),
                |next| {
                    self.persistence
                        .store(next)
                        .map_err(LightingPaletteError::NotPersisted)
                },
            )?;
            *state.palette
        };

        self.notify.notify_one();

        Ok(candidate)
    }
}

impl<P: LightingPersistence> LightingStatusSource for LightingService<P> {
    fn lighting_status(&self) -> LightingMetricsDto {
        self.lock().status
    }
}

impl<P: LightingPersistence> LightingStatusSource for Arc<LightingService<P>> {
    fn lighting_status(&self) -> LightingMetricsDto {
        self.as_ref().lighting_status()
    }
}
