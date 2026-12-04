use anyhow::Context;
use aquarium_controller::adapters::outbound::ds18b20::OneWireBus;
use aquarium_controller::adapters::outbound::i2c::ads1115::{Ads1115Bus, AnalogFrontEnd};
use aquarium_controller::adapters::outbound::i2c::mcp23017::Mcp23017Registers;
use aquarium_controller::adapters::outbound::i2c::shared::SharedI2c;
use aquarium_controller::adapters::outbound::lighting::RgbwOutputs;
use aquarium_controller::adapters::outbound::pwm::{self, LedcBank};
use aquarium_controller::adapters::outbound::relay::{
    RelayOutputs, ReservoirRelayOutputs, SolenoidRelayOutput,
};
use aquarium_controller::adapters::outbound::ssr::SsrOutputs;
use aquarium_controller::adapters::outbound::sump_light::SumpLightOutput;
use aquarium_core::domain::floats::FloatRole;
use aquarium_core::domain::water::WaterLevelRole;
use aquarium_core::protocol::ads1115::Channel;
use aquarium_core::protocol::mcp23017::{Expander, ExpanderConfig};
use esp_idf_hal::gpio::{
    Gpio1, Gpio10, Gpio11, Gpio12, Gpio13, Gpio14, Gpio15, Gpio16, Gpio17, Gpio18, Gpio2, Gpio21,
    Gpio38, Gpio39, Gpio4, Gpio40, Gpio41, Gpio42, Gpio47, Gpio48, Gpio5, Gpio6, Gpio7, Gpio8,
    Gpio9, Output, PinDriver,
};
use esp_idf_hal::i2c::{I2cConfig, I2cDriver, I2C0, I2C1};
use esp_idf_hal::ledc::{CHANNEL0, CHANNEL1, CHANNEL2, CHANNEL3, TIMER0};
use esp_idf_hal::modem::Modem;
use esp_idf_hal::peripherals::Peripherals;
use esp_idf_hal::sys::EspError;
use esp_idf_hal::task::watchdog::TWDT;
use esp_idf_hal::units::FromValueType;
use std::time::Duration;
use tokio::time::Instant;

use crate::SETTINGS;

const I2C_BAUDRATE_KHZ: u32 = 400;
const LEVEL_I2C_BAUDRATE_KHZ: u32 = 100;
const MCP23017_ADDRESS: u8 = 0x20;
const EXPANDER_INPUT_MASK: u16 = 0x7F7F;
const EXPANDER_PULLUP_MASK: u16 = EXPANDER_INPUT_MASK;
const EXPANDER: ExpanderConfig = ExpanderConfig::new(EXPANDER_INPUT_MASK, EXPANDER_PULLUP_MASK);
const EXPANDER_RETRY_MIN: Duration = Duration::from_secs(1);
const EXPANDER_RETRY_MAX: Duration = Duration::from_secs(10);

pub const LEVEL_SENSOR_PINS: [u8; WaterLevelRole::COUNT] = [0, 1, 2, 3, 4, 5, 6, 8];
pub const FLOAT_PINS: [u8; FloatRole::COUNT] = [0, 1, 2, 3];

const _: () = {
    let mut i = 0;
    while i < LEVEL_SENSOR_PINS.len() {
        assert!(EXPANDER_INPUT_MASK & (1 << LEVEL_SENSOR_PINS[i]) != 0);
        i += 1;
    }
    let mut i = 0;
    while i < FLOAT_PINS.len() {
        assert!(EXPANDER_INPUT_MASK & (1 << FLOAT_PINS[i]) != 0);
        i += 1;
    }
};

pub struct Board {
    pub i2c: I2cBus,
    pub level_i2c: LevelBus,
    pub pumps: PumpPins,
    pub reservoir: ReservoirPins,
    pub flood: (Gpio38<'static>, Gpio48<'static>),
    pub heaters: HeaterPins,
    pub rgbw: RgbwPins,
    pub sump_light: SumpLightPin,
    pub co2: SolenoidRelayOutput<'static>,
    pub reserved: ReservedOutputPins,
    pub temperature: TemperaturePin,
    pub modem: Modem<'static>,
    pub twdt: TWDT<'static>,
}

impl Board {
    pub fn with_co2_valve_closed(peripherals: Peripherals) -> anyhow::Result<Self> {
        let pins = peripherals.pins;
        let co2 = Co2Pin(pins.gpio2).open()?;

        Ok(Self {
            i2c: I2cBus(peripherals.i2c0, pins.gpio8, pins.gpio9),
            level_i2c: LevelBus(peripherals.i2c1, pins.gpio1, pins.gpio39),
            pumps: PumpPins(pins.gpio5, pins.gpio6, pins.gpio7, pins.gpio16),
            reservoir: ReservoirPins(pins.gpio40, pins.gpio41, pins.gpio42, pins.gpio47),
            flood: (pins.gpio38, pins.gpio48),
            heaters: HeaterPins(pins.gpio17, pins.gpio18),
            rgbw: RgbwPins {
                timer: peripherals.ledc.timer0,
                red: (peripherals.ledc.channel0, pins.gpio10),
                green: (peripherals.ledc.channel1, pins.gpio11),
                blue: (peripherals.ledc.channel2, pins.gpio12),
                white: (peripherals.ledc.channel3, pins.gpio13),
            },
            sump_light: SumpLightPin(pins.gpio14),
            co2,
            reserved: ReservedOutputPins(pins.gpio15, pins.gpio21),
            temperature: TemperaturePin(pins.gpio4),
            modem: peripherals.modem,
            twdt: peripherals.twdt,
        })
    }
}

pub struct RgbwPins {
    timer: TIMER0<'static>,
    red: (CHANNEL0<'static>, Gpio10<'static>),
    green: (CHANNEL1<'static>, Gpio11<'static>),
    blue: (CHANNEL2<'static>, Gpio12<'static>),
    white: (CHANNEL3<'static>, Gpio13<'static>),
}

impl RgbwPins {
    pub fn open(self, freq_hz: u32) -> anyhow::Result<RgbwOutputs<'static>> {
        let timer: &'static _ = Box::leak(Box::new(
            pwm::timer(self.timer, freq_hz).context("Failed to initialize the RGBW PWM timer")?,
        ));

        let bank = LedcBank::new([
            pwm::off_channel(self.red.0, timer, self.red.1)
                .context("Failed to initialize the RGBW PWM channels")?,
            pwm::off_channel(self.green.0, timer, self.green.1)
                .context("Failed to initialize the RGBW PWM channels")?,
            pwm::off_channel(self.blue.0, timer, self.blue.1)
                .context("Failed to initialize the RGBW PWM channels")?,
            pwm::off_channel(self.white.0, timer, self.white.1)
                .context("Failed to initialize the RGBW PWM channels")?,
        ]);

        Ok(RgbwOutputs::new(bank))
    }
}

pub struct SumpLightPin(Gpio14<'static>);

impl SumpLightPin {
    pub fn open(self) -> anyhow::Result<SumpLightOutput<'static>> {
        SumpLightOutput::new(self.0).context("Failed to initialize the sump light output")
    }
}

struct Co2Pin(Gpio2<'static>);

impl Co2Pin {
    fn open(self) -> anyhow::Result<SolenoidRelayOutput<'static>> {
        SolenoidRelayOutput::new(self.0, SETTINGS.co2.contact)
            .context("Failed to initialize the CO2 solenoid relay output")
    }
}

pub struct ReservedOutputPins(Gpio15<'static>, Gpio21<'static>);

impl ReservedOutputPins {
    pub fn hold_low(self) -> anyhow::Result<[PinDriver<'static, Output>; 2]> {
        let drive = || -> Result<_, EspError> {
            let mut fans = PinDriver::output(self.0)?;
            fans.set_low()?;
            let mut spare = PinDriver::output(self.1)?;
            spare.set_low()?;
            Ok([fans, spare])
        };

        drive().context("Failed to hold the reserved MOSFET outputs low")
    }
}

pub struct PumpPins(
    Gpio5<'static>,
    Gpio6<'static>,
    Gpio7<'static>,
    Gpio16<'static>,
);

impl PumpPins {
    pub fn open(self) -> anyhow::Result<RelayOutputs<'static>> {
        RelayOutputs::new(self.0, self.1, self.2, self.3, SETTINGS.pumps.contacts)
            .context("Failed to initialize the pump relay outputs")
    }
}

pub struct ReservoirPins(
    Gpio40<'static>,
    Gpio41<'static>,
    Gpio42<'static>,
    Gpio47<'static>,
);

impl ReservoirPins {
    pub fn open(self) -> anyhow::Result<ReservoirRelayOutputs<'static>> {
        ReservoirRelayOutputs::new(self.0, self.1, self.2, self.3, SETTINGS.reservoir.contacts)
            .context("Failed to initialize the barrel relay outputs")
    }
}

pub struct HeaterPins(Gpio17<'static>, Gpio18<'static>);

impl HeaterPins {
    pub fn open(self) -> anyhow::Result<SsrOutputs<'static>> {
        SsrOutputs::new(self.0, self.1).context("Failed to initialize the heater SSR outputs")
    }
}

pub struct TemperaturePin(Gpio4<'static>);

impl TemperaturePin {
    pub fn open(self) -> anyhow::Result<OneWireBus<'static>> {
        OneWireBus::new(self.0).context("Failed to initialize 1-Wire bus")
    }
}

pub struct I2cBus(I2C0<'static>, Gpio8<'static>, Gpio9<'static>);

impl I2cBus {
    pub fn open(self) -> anyhow::Result<SharedI2c<'static>> {
        let Self(i2c, sda, scl) = self;
        let config = I2cConfig::new().baudrate(I2C_BAUDRATE_KHZ.kHz().into());

        let driver =
            I2cDriver::new(i2c, sda, scl, &config).context("Failed to initialize the I2C bus")?;

        Ok(SharedI2c::new(driver))
    }
}

pub struct LevelBus(I2C1<'static>, Gpio1<'static>, Gpio39<'static>);

impl LevelBus {
    pub fn open(self) -> anyhow::Result<SharedI2c<'static>> {
        let Self(i2c, sda, scl) = self;
        let config = I2cConfig::new().baudrate(LEVEL_I2C_BAUDRATE_KHZ.kHz().into());

        let driver = I2cDriver::new(i2c, sda, scl, &config)
            .context("Failed to initialize the water level I2C bus")?;

        Ok(SharedI2c::new(driver))
    }
}

pub fn analog_front_end(
    bus: SharedI2c<'static>,
    ph_channel: Option<Channel>,
    tds_channel: Option<Channel>,
) -> AnalogFrontEnd<'static> {
    let analog = &SETTINGS.sensors.analog;

    AnalogFrontEnd::new(
        Ads1115Bus::new(bus, analog.address, analog.gain, analog.data_rate),
        ph_channel,
        tds_channel,
        analog.samples_per_reading,
    )
}

pub fn level_expander(bus: SharedI2c<'static>) -> Expander<Mcp23017Registers<'static>> {
    Expander::new(
        Mcp23017Registers::new(bus, MCP23017_ADDRESS),
        EXPANDER,
        EXPANDER_RETRY_MIN,
        EXPANDER_RETRY_MAX,
        Instant::now(),
    )
}

pub fn float_expander(bus: SharedI2c<'static>) -> Expander<Mcp23017Registers<'static>> {
    Expander::new(
        Mcp23017Registers::new(bus, SETTINGS.sensors.floats.address),
        EXPANDER,
        EXPANDER_RETRY_MIN,
        EXPANDER_RETRY_MAX,
        Instant::now(),
    )
}
