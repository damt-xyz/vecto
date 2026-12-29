//! Stage timings. A browser gives a plain WebAssembly module no clock: they are zero there.

#[cfg(not(target_family = "wasm"))]
pub struct Clock(std::time::Instant);
#[cfg(target_family = "wasm")]
pub struct Clock;

impl Clock {
    pub fn start() -> Clock {
        #[cfg(not(target_family = "wasm"))]
        return Clock(std::time::Instant::now());
        #[cfg(target_family = "wasm")]
        Clock
    }

    pub fn ms(&self) -> u64 {
        #[cfg(not(target_family = "wasm"))]
        return self.0.elapsed().as_millis() as u64;
        #[cfg(target_family = "wasm")]
        0
    }
}
