#[cfg(target_os = "espidf")]
pub use hw::{I2cChannel, Pca9548};

#[cfg(target_os = "espidf")]
mod hw {
    use std::sync::{Arc, Mutex, MutexGuard};

    use esp_idf_hal::delay::TickType;
    use esp_idf_hal::i2c::I2cDriver;
    use esp_idf_hal::sys::{EspError, TickType_t};

    const TRANSACTION_TIMEOUT_MS: u64 = 100;

    const PCA9548_ADDRESS: u8 = 0x70;

    pub struct Pca9548<'d> {
        driver: Arc<Mutex<I2cDriver<'d>>>,
    }

    impl<'d> Pca9548<'d> {
        pub fn new(driver: I2cDriver<'d>) -> Self {
            Self {
                driver: Arc::new(Mutex::new(driver)),
            }
        }

        pub fn channel<const N: u8>(&self) -> I2cChannel<'d> {
            const { assert!(N < 8) };
            I2cChannel {
                driver: Arc::clone(&self.driver),
                mask: 1 << N,
            }
        }
    }

    pub struct I2cChannel<'d> {
        driver: Arc<Mutex<I2cDriver<'d>>>,
        mask: u8,
    }

    impl<'d> I2cChannel<'d> {
        // The STOP commits the one-hot selection. Keep the guard through the device transfer.
        fn select(&self) -> Result<MutexGuard<'_, I2cDriver<'d>>, EspError> {
            let mut bus = self.driver.lock().unwrap_or_else(|e| e.into_inner());
            bus.write(PCA9548_ADDRESS, &[self.mask], Self::timeout())?;
            Ok(bus)
        }

        const fn timeout() -> TickType_t {
            TickType::new_millis(TRANSACTION_TIMEOUT_MS).ticks()
        }

        pub fn write(&self, address: u8, bytes: &[u8]) -> Result<(), EspError> {
            self.select()?.write(address, bytes, Self::timeout())
        }

        pub fn write_read(
            &self,
            address: u8,
            write: &[u8],
            read: &mut [u8],
        ) -> Result<(), EspError> {
            self.select()?
                .write_read(address, write, read, Self::timeout())
        }
    }
}
