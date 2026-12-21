use std::ffi::CStr;
use std::time::Duration;

use aquarium_core::application::heater::Divergence;
use aquarium_core::application::{PumpTiming, ReservoirTiming};
use aquarium_core::domain::calibration::{Calibration, PhCalibration};
use aquarium_core::domain::co2::Co2Settings;
use aquarium_core::domain::heater::{HeaterSettings, ZoneSettings};
use aquarium_core::domain::pump::PumpSettings;
use aquarium_core::domain::reservoir::ReservoirSettings;
use aquarium_core::protocol::ads1115::{Channel, DataRate, Gain, DEFAULT_ADDRESS};
use aquarium_core::secret::Secret;
use esp_idf_svc::wifi::{AuthMethod, PmfConfiguration};

use crate::adapters::outbound::ds18b20::RomAddress;
use crate::adapters::outbound::influx::InfluxSettings;
use crate::adapters::outbound::relay::Contact;
use crate::adapters::outbound::xkc_y25::{FilterConfig, Polarity};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComponentMode {
    Off,
    Initialized,
    Running,
}

impl ComponentMode {
    pub const fn is_initialized(self) -> bool {
        !matches!(self, Self::Off)
    }

    pub const fn is_running(self) -> bool {
        matches!(self, Self::Running)
    }
}

#[derive(Debug)]
pub struct ComponentSettings {
    pub wifi: ComponentMode,
    pub http: ComponentMode,
    pub temperature: ComponentMode,
    pub telemetry: ComponentMode,
    pub water_level: ComponentMode,
    pub floats: ComponentMode,
    pub influx: ComponentMode,
    pub ph: ComponentMode,
    pub tds: ComponentMode,
    pub heaters: ComponentMode,
    pub pumps: ComponentMode,
    pub flood: ComponentMode,
    pub reservoir: ComponentMode,
    pub lighting: ComponentMode,
    pub sump_light: ComponentMode,
    pub co2: ComponentMode,
    pub health: ComponentMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunMode {
    Normal,
    Debug,
    RomDiscovery,
    AdcProbe,
    SsrProbe,
    RelayProbe,
}

#[derive(Debug)]
pub struct Settings {
    pub run_mode: RunMode,
    pub timezone: &'static str,
    pub components: ComponentSettings,
    pub wifi: WifiSettings,
    pub http: HttpSettings,
    pub sensors: SensorSettings,
    pub influx: Option<InfluxSettings>,
    pub heaters: HeaterControlSettings,
    pub pumps: PumpControlSettings,
    pub reservoir: ReservoirControlSettings,
    pub lighting: LightingSettings,
    pub debug: DebugSettings,
    pub watchdog: WatchdogSettings,
    pub co2: Co2ControlSettings,
}

#[derive(Debug)]
pub struct ReservoirControlSettings {
    pub contacts: [Contact; 4],
    pub timing: ReservoirTiming,
    pub defaults: ReservoirSettings,
}

#[derive(Debug)]
pub struct PumpControlSettings {
    pub contacts: [Contact; 4],
    pub timing: PumpTiming,
    pub defaults: PumpSettings,
}

#[derive(Debug)]
pub struct HeaterControlSettings {
    pub defaults: HeaterSettings,
    pub divergence: Divergence,
    pub watchdog: Duration,
}

#[derive(Debug)]
pub struct Co2ControlSettings {
    pub contact: Contact,
    pub stale_check: Duration,
    pub snapshot_stale: Duration,
    pub ph_stale: Duration,
    pub defaults: Co2Settings,
}

#[derive(Debug, Clone)]
pub struct WifiSettings {
    pub ssid: &'static str,
    pub password: Secret<&'static str>,
    pub auth_method: AuthMethod,
    pub pmf: PmfConfiguration,
    pub country: &'static CStr,
}

#[derive(Debug)]
pub struct HttpSettings {
    pub port: u16,
    pub max_connections: usize,
    pub sse_keepalive: Duration,
    pub token: Secret<&'static str>,
    pub read_token: Secret<&'static str>,
    pub cors_origin: &'static str,
}

#[derive(Debug)]
pub struct SensorSettings {
    pub pca9548_enabled: bool,
    pub read_interval: Duration,
    pub tank_rom: RomAddress,
    pub sump_rom: RomAddress,
    pub target_celsius: f32,
    pub level: LevelSettings,
    pub floats: FloatSettings,
    pub ph: PhSettings,
    pub analog: AnalogSettings,
    pub calibration: Calibration,
}

#[derive(Debug)]
pub struct PhSettings {
    pub nominal_volts_per_ph: f32,
}

#[derive(Debug)]
pub struct AnalogSettings {
    pub address: u8,
    pub gain: Gain,
    pub data_rate: DataRate,
    pub samples_per_reading: u16,
    pub ph_channel: Option<Channel>,
    pub tds_channel: Option<Channel>,
}

#[derive(Debug)]
pub struct LevelSettings {
    pub poll_interval: Duration,
    pub polarity: Polarity,
    pub filter: FilterConfig,
}

#[derive(Debug)]
pub struct FloatSettings {
    pub address: u8,
    pub poll_interval: Duration,
    pub polarity: Polarity,
    pub filter: FilterConfig,
}

#[derive(Debug)]
pub struct LightingSettings {
    pub pwm_freq_hz: u32,
    pub update_interval: Duration,
}

#[derive(Debug)]
pub struct DebugSettings {
    pub output_limit: Duration,
    pub heater_limit: Duration,
    pub interlock_interval: Duration,
}

#[derive(Debug)]
pub struct WatchdogSettings {
    pub check: Duration,
    pub timeout: Duration,
    pub fast_budget: Duration,
    pub telemetry_budget: Duration,
    pub sump_light_beat: Duration,
    pub startup_grace: Duration,
    pub stack_size: usize,
}

impl Settings {
    pub const fn from_env() -> Self {
        Self {
            run_mode: RunMode::Normal,
            timezone: "CET-1CEST,M3.5.0,M10.5.0/3",
            components: ComponentSettings {
                wifi: ComponentMode::Running,
                http: ComponentMode::Running,
                temperature: ComponentMode::Running,
                telemetry: ComponentMode::Running,
                water_level: ComponentMode::Off,
                floats: ComponentMode::Off,
                influx: ComponentMode::Off,
                ph: ComponentMode::Running,
                tds: ComponentMode::Running,
                heaters: ComponentMode::Running,
                pumps: ComponentMode::Running,
                flood: ComponentMode::Off,
                reservoir: ComponentMode::Off,
                lighting: ComponentMode::Off,
                sump_light: ComponentMode::Off,
                co2: ComponentMode::Off,
                health: ComponentMode::Running,
            },
            wifi: WifiSettings {
                ssid: env!("WIFI_SSID"),
                password: Secret::new(env!("WIFI_PASS")),
                auth_method: wifi_security(option_env!("WIFI_AUTH")).0,
                pmf: wifi_security(option_env!("WIFI_AUTH")).1,
                country: c"PL",
            },
            http: HttpSettings {
                port: 80,
                max_connections: 4,
                sse_keepalive: Duration::from_secs(15),
                token: Secret::new(env!("API_TOKEN")),
                read_token: Secret::new(env!("API_READ_TOKEN")),
                cors_origin: "*",
            },
            sensors: SensorSettings {
                pca9548_enabled: false,
                read_interval: Duration::from_secs(2),
                tank_rom: [0x28, 0x50, 0x31, 0x83, 0x7C, 0x25, 0x0B, 0x62],
                sump_rom: [0x28, 0x9D, 0x32, 0x08, 0x7D, 0x25, 0x0B, 0x1F],
                target_celsius: 27.0,
                ph: PhSettings {
                    nominal_volts_per_ph: 0.05916,
                },
                analog: AnalogSettings {
                    address: DEFAULT_ADDRESS,
                    gain: Gain::Fsr4_096,
                    data_rate: DataRate::Sps128,
                    samples_per_reading: 16,
                    ph_channel: Some(Channel::A1),
                    tds_channel: Some(Channel::A0),
                },
                calibration: Calibration {
                    ph: PhCalibration {
                        neutral_volts: 1.500,
                        acid_volts: 1.67748,
                        calibrated_at_celsius: 25.0,
                    },
                    makeup_tank_celsius: 25.0,
                    tds_factor: 1.0,
                },
                level: LevelSettings {
                    poll_interval: Duration::from_millis(100),
                    polarity: Polarity::ActiveLow,
                    filter: FilterConfig {
                        debounce_samples: 10,
                        flap_window_samples: 300,
                        flap_max_transitions: 60,
                    },
                },
                floats: FloatSettings {
                    address: 0x21,
                    poll_interval: Duration::from_millis(100),
                    polarity: Polarity::ActiveLow,
                    filter: FilterConfig {
                        debounce_samples: 10,
                        flap_window_samples: 300,
                        flap_max_transitions: 60,
                    },
                },
            },
            influx: influx_from_env(),
            heaters: HeaterControlSettings {
                defaults: HeaterSettings {
                    tank: ZoneSettings {
                        target_celsius: 27.0,
                        hysteresis_celsius: 0.3,
                    },
                    sump: ZoneSettings {
                        target_celsius: 27.0,
                        hysteresis_celsius: 0.3,
                    },
                    cutoff_celsius: 30.0,
                },
                watchdog: Duration::from_secs(6),
                divergence: Divergence {
                    celsius: 2.0,
                    duration: Duration::from_secs(600),
                },
            },
            reservoir: ReservoirControlSettings {
                contacts: [Contact::NormallyOpen; 4],
                timing: ReservoirTiming::DEFAULT,
                defaults: ReservoirSettings::DEFAULT,
            },
            lighting: LightingSettings {
                pwm_freq_hz: 1_000,
                update_interval: Duration::from_secs(30),
            },
            debug: DebugSettings {
                output_limit: Duration::from_secs(600),
                heater_limit: Duration::from_secs(120),
                interlock_interval: Duration::from_secs(1),
            },
            watchdog: WatchdogSettings {
                check: Duration::from_secs(2),
                timeout: Duration::from_secs(10),
                fast_budget: Duration::from_secs(2),
                telemetry_budget: Duration::from_secs(10),
                sump_light_beat: Duration::from_secs(10),
                startup_grace: Duration::from_secs(30),
                stack_size: 16 * 1024,
            },
            co2: Co2ControlSettings {
                contact: Contact::NormallyOpen,
                stale_check: Duration::from_secs(1),
                snapshot_stale: Duration::from_secs(10),
                ph_stale: Duration::from_secs(10),
                defaults: Co2Settings::DEFAULT,
            },
            pumps: PumpControlSettings {
                contacts: [
                    Contact::NormallyClosed,
                    Contact::NormallyClosed,
                    Contact::NormallyOpen,
                    Contact::NormallyOpen,
                ],
                timing: PumpTiming::DEFAULT,
                defaults: PumpSettings::DEFAULT,
            },
        }
    }
}

const fn wifi_security(mode: Option<&str>) -> (AuthMethod, PmfConfiguration) {
    let mode = match mode {
        Some(mode) => mode,
        None => "wpa3",
    };
    if str_eq(mode, "wpa3") {
        (
            AuthMethod::WPA3Personal,
            PmfConfiguration::Capable { required: true },
        )
    } else if str_eq(mode, "wpa2wpa3") {
        (
            AuthMethod::WPA2WPA3Personal,
            PmfConfiguration::Capable { required: false },
        )
    } else if str_eq(mode, "wpa2") {
        (AuthMethod::WPA2Personal, PmfConfiguration::NotCapable)
    } else {
        panic!("WIFI_AUTH must be wpa3, wpa2wpa3 or wpa2")
    }
}

const fn str_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

const fn influx_from_env() -> Option<InfluxSettings> {
    match (
        option_env!("INFLUX_URL"),
        option_env!("INFLUX_ORG"),
        option_env!("INFLUX_BUCKET"),
        option_env!("INFLUX_TOKEN"),
    ) {
        (Some(url), Some(org), Some(bucket), Some(token)) => Some(InfluxSettings {
            url,
            org,
            bucket,
            token: Secret::new(token),
            buffer_capacity: 1000,
            batch_max_snapshots: 100,
            retry_backoff: Duration::from_secs(30),
            request_timeout: Duration::from_secs(10),
            worker_stack_size: 12 * 1024,
        }),
        _ => None,
    }
}
