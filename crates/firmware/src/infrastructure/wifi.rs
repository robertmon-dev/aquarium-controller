use std::time::Duration;

use esp_idf_svc::eventloop::{EspSubscription, EspSystemEventLoop, System};
use esp_idf_svc::hal::modem::WifiModemPeripheral;
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use esp_idf_svc::sys::{self, esp, EspError};
use esp_idf_svc::timer::EspTaskTimerService;
use esp_idf_svc::wifi::{
    AsyncWifi, ClientConfiguration, Configuration, EspWifi, PmfConfiguration, WifiEvent,
};
use tokio::time::sleep;
use tracing::{info, warn};

use crate::settings::WifiSettings;

const RETRY_MIN: Duration = Duration::from_secs(2);
const RETRY_MAX: Duration = Duration::from_secs(60);

#[derive(Debug, thiserror::Error)]
pub enum WifiError {
    #[error("WiFi driver error: {0}")]
    Driver(#[from] EspError),

    #[error("SSID is too long (max 32 bytes)")]
    SsidTooLong,

    #[error("Password is too long (max 64 bytes)")]
    PasswordTooLong,
}

pub struct WifiManager {
    wifi: AsyncWifi<EspWifi<'static>>,
    _disconnects: EspSubscription<'static, System>,
}

impl WifiManager {
    pub fn new<M: WifiModemPeripheral + 'static>(
        modem: M,
        sys_loop: EspSystemEventLoop,
        nvs: Option<EspDefaultNvsPartition>,
        config: &WifiSettings,
    ) -> Result<Self, WifiError> {
        let timer_service = EspTaskTimerService::new()?;

        let disconnects = sys_loop.subscribe::<WifiEvent, _>(|event| {
            if let WifiEvent::StaDisconnected(event) = event {
                let reason = event.reason();
                warn!(
                    reason,
                    cause = disconnect_cause(reason),
                    rssi = event.rssi(),
                    "WiFi station disconnected"
                );
            }
        })?;

        let mut wifi = AsyncWifi::wrap(
            EspWifi::new(modem, sys_loop.clone(), nvs)?,
            sys_loop,
            timer_service,
        )?;

        esp!(unsafe { sys::esp_wifi_set_country_code(config.country.as_ptr(), true) })?;

        wifi.set_configuration(&Configuration::Client(ClientConfiguration {
            ssid: config.ssid.try_into().map_err(|_| WifiError::SsidTooLong)?,
            password: config
                .password
                .expose()
                .try_into()
                .map_err(|_| WifiError::PasswordTooLong)?,
            auth_method: config.auth_method,
            pmf_cfg: config.pmf,
            ..Default::default()
        }))?;
        harden_station(config)?;

        Ok(Self {
            wifi,
            _disconnects: disconnects,
        })
    }

    pub async fn run(mut self) {
        let mut backoff = RETRY_MIN;

        loop {
            match self.connect().await {
                Ok(()) => {
                    backoff = RETRY_MIN;
                    self.log_ip();

                    if let Err(e) = self.wifi.wifi_wait(|w| w.is_connected(), None).await {
                        warn!(error = %e, "Failed while waiting for WiFi disconnect");
                        sleep(RETRY_MIN).await;
                    }

                    warn!("WiFi disconnected, reconnecting");
                }
                Err(e) => {
                    warn!(error = %e, retry_in_s = backoff.as_secs(), "WiFi connection failed");

                    let _ = self.wifi.disconnect().await;

                    sleep(backoff).await;
                    backoff = (backoff * 2).min(RETRY_MAX);
                }
            }
        }
    }

    async fn connect(&mut self) -> Result<(), EspError> {
        if !self.wifi.is_started()? {
            self.wifi.start().await?;
        }
        self.wifi.connect().await?;
        self.wifi.wait_netif_up().await?;
        Ok(())
    }

    fn log_ip(&self) {
        match self.wifi.wifi().sta_netif().get_ip_info() {
            Ok(ip) => info!(ip = %ip.ip, "WiFi connected"),
            Err(e) => info!(error = %e, "WiFi connected (IP info unavailable)"),
        }
    }
}

fn harden_station(config: &WifiSettings) -> Result<(), EspError> {
    let mut raw = sys::wifi_config_t::default();
    esp!(unsafe { sys::esp_wifi_get_config(sys::wifi_interface_t_WIFI_IF_STA, &mut raw) })?;
    raw.sta.sae_pwe_h2e = sys::wifi_sae_pwe_method_t_WPA3_SAE_PWE_BOTH;
    raw.sta.pmf_cfg.capable = !matches!(config.pmf, PmfConfiguration::NotCapable);
    raw.sta.pmf_cfg.required = matches!(config.pmf, PmfConfiguration::Capable { required: true });
    esp!(unsafe { sys::esp_wifi_set_config(sys::wifi_interface_t_WIFI_IF_STA, &mut raw) })
}

fn disconnect_cause(reason: u16) -> &'static str {
    match u32::from(reason) {
        sys::wifi_err_reason_t_WIFI_REASON_AUTH_EXPIRE => "authentication expired",
        sys::wifi_err_reason_t_WIFI_REASON_MIC_FAILURE => "MIC failure",
        sys::wifi_err_reason_t_WIFI_REASON_4WAY_HANDSHAKE_TIMEOUT => {
            "4-way handshake timeout, wrong password?"
        }
        sys::wifi_err_reason_t_WIFI_REASON_BEACON_TIMEOUT => "beacon timeout",
        sys::wifi_err_reason_t_WIFI_REASON_NO_AP_FOUND => "SSID not found",
        sys::wifi_err_reason_t_WIFI_REASON_AUTH_FAIL => "authentication failed, wrong password?",
        sys::wifi_err_reason_t_WIFI_REASON_ASSOC_FAIL => "association failed",
        sys::wifi_err_reason_t_WIFI_REASON_HANDSHAKE_TIMEOUT => "handshake timeout",
        sys::wifi_err_reason_t_WIFI_REASON_CONNECTION_FAIL => "connection failed",
        sys::wifi_err_reason_t_WIFI_REASON_SA_QUERY_TIMEOUT => "SA query timeout",
        sys::wifi_err_reason_t_WIFI_REASON_NO_AP_FOUND_W_COMPATIBLE_SECURITY => {
            "SSID found, but not with a compatible security mode"
        }
        sys::wifi_err_reason_t_WIFI_REASON_NO_AP_FOUND_IN_AUTHMODE_THRESHOLD => {
            "SSID found, but below the WIFI_AUTH security threshold"
        }
        sys::wifi_err_reason_t_WIFI_REASON_NO_AP_FOUND_IN_RSSI_THRESHOLD => "signal too weak",
        _ => "see wifi_err_reason_t",
    }
}
