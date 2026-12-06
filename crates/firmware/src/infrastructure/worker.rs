use esp_idf_hal::task::thread::{MallocCap, ThreadSpawnConfiguration};
use std::ffi::CStr;

pub fn spawn_worker(
    name: &'static CStr,
    memory: MallocCap,
    stack_size: usize,
    run: impl FnOnce() + Send + 'static,
) -> anyhow::Result<()> {
    let previous = ThreadSpawnConfiguration::get().unwrap_or_default();
    ThreadSpawnConfiguration {
        name: Some(name),
        stack_alloc_caps: memory | MallocCap::Cap8bit,
        ..Default::default()
    }
    .set()?;
    let thread = std::thread::Builder::new()
        .stack_size(stack_size)
        .spawn(run);
    previous.set()?;
    thread?;
    Ok(())
}
