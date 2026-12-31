# aquarium-controller

**aquarium-controller** is ESP32-S3 firmware for a freshwater planted tank controller, written in Rust on top of ESP-IDF. It samples the tank (DS18B20 temperature probes, XKC-Y25 non-contact water-level sensors behind an MCP23017 I2C expander, analog pH and TDS probes behind an ADS1115), drives heaters, pumps, barrel relays, the CO2 solenoid and PWM lighting, publishes a single telemetry snapshot over HTTP and SSE, and optionally streams the same snapshots to InfluxDB. The code is split into a hardware-free `aquarium-core` crate — domain, protocols, ports and the HTTP layer, all testable on the host — and a thin firmware crate that wires real peripherals into those ports.

## The prototype

![Prototype control panel on the test bench](assets/prototype-panel.jpg)

Bench prototype from testing: one ESP32-S3 runs heaters, pumps, valves and sensors through SSRs, relay and MOSFET modules, with mains and low voltage in separate trays. It is currently used to test an SN74HCT module driving the lighting. Layout will change in the production build; the carrier PCB is in [`packages/pcb`](packages/pcb).

On this prototype the flood probes go to the ESP32 and the float switches to the MCP23017. Both simply short their input to ground; I also tried wiring them through 3V3 and the ground connection worked better.

## Screenshots

The web app, rendered against simulated telemetry and history.

**Dashboard:** live telemetry over SSE: temperature, the water-level schematic with float switches and flood probes, CO2, filtration, top-off, pumps, lighting and system health.

![Dashboard](screens/dashboard.png)

**History:** 24 hours from InfluxDB: water temperature against the target, the pH dip while CO2 doses through the photoperiod, the RGBW lighting schedule, and the flow drop during a water change.

![History](screens/history.png)

**Settings:** the device connection, device health, the CO2 schedule, and the Iron Vox notification channels.

![Settings](screens/settings.png)

## Hardware

### DS18B20 temperature probes (shared 1-Wire bus)

Both probes sit on one 1-Wire bus. A single 4.7 kΩ pull-up between `3V3` and the data line serves the whole bus — do not add one per probe.

```text
ESP32-S3                               Junction                      Both probes

3V3 ──────────────┬──────────────────  VCC  ───────────────────────  Red
                  │
              [4.7 kΩ]
                  │
GPIO4 ────────────┴──────────────────  DATA ───────────────────────  Yellow / White
(1-Wire data)
GND ─────────────────────────────────  GND  ───────────────────────  Black / Blue
```

The junction is a solder joint or a terminal block: each of the three lines is shared, and both probes hang off it in parallel — sump and main tank are wired identically.

Notes:
* Probes are powered normally (VCC wired), not parasitically. The bus driver still detects parasite-powered devices and reports them.
* Each DS18B20 has a unique 64-bit ROM address, so both probes share the bus and are addressed individually — see [Identifying the probes](#identifying-the-probes).
* Keep the bus below a few metres of cable; for longer runs use shielded/twisted cable and keep the pull-up at the ESP32 end.

### I2C bus

By default, the ADS1115 and both MCP23017 expanders share I2C0 at 100 kHz. Wire all SDA pins to ESP32-S3 `GPIO8`, all SCL pins to `GPIO9`, and connect the module grounds. Pull SDA and SCL up to 3V3. For the external box, route SDA and SCL each twisted with ground and away from pump and heater wiring.

| Device | I2C address | Port when using the optional PCA9548 |
|---|---|---|
| ADS1115 for pH and TDS | `0x48` | 0 |
| MCP23017 for float contacts (A0 high, A1–A2 low) | `0x21` | 1 |
| MCP23017 for water levels in the external box (A0–A2 low) | `0x20` | 2 |

To use the Adafruit PCA9548, set `sensors.pca9548_enabled` to `true` in `crates/firmware/src/settings.rs` and rebuild. Connect GPIO8/GPIO9 to its upstream SDA/SCL, supply V+ from 3V3, share ground, set Vlogic to V+ and leave address jumpers A0–A2 open for `0x70`. Use the downstream ports listed above. The board provides upstream pull-ups. Each populated output needs pull-ups to 3V3 on the module or branch. [Adafruit pinout and pull-up details](https://learn.adafruit.com/adafruit-pca9548-8-channel-stemma-qt-qwiic-i2c-multiplexer/pinouts)

The firmware opens I2C0 when any of `ph`, `tds`, `floats` or `water_level` is initialized. Each bus operation has a 100 ms timeout. With the PCA9548 enabled, channel selection and the device transfer share one bus lock. A selected branch holding SDA or SCL low can block all three devices until the line is released or the mux is reset.

### ADS1115 analog front-end

Both analog probes read through one ADS1115, a 16-bit ADC on I2C. The ESP32-S3 internal ADC is not used for them: it is noisier and non-linear, and a single external converter keeps both channels on the same reference.

```text
ESP32-S3 (shared I2C bus)              ADS1115 module (address 0x48)

3V3 ─────────────────────────────────  VDD
GND ─────────────────────────────────  GND
GPIO8 ───────────────────────────────  SDA
GPIO9 ───────────────────────────────  SCL
                                       ADDR   (module pull-down -> 0x48)
                                       ALRT   (unused, comparator disabled)

                                       A0 ──  TDS board analog out
                                       A1 ──  pH board analog out
                                       A2 ──  unused
                                       A3 ──  unused
```

Notes:
* **Both probe boards must run from the same `3V3` rail as the ADS1115.** Absolute maximum on an analog input is VDD + 0.3 V; a board fed from 5 V can exceed that, and some pH boards drive their output towards the supply rail when the electrode is unplugged. Nothing in firmware can protect the converter from that.
* `ADDR` needs no wiring: the breakout module pulls it down on board, which selects address `0x48`. Only a bare ADS1115 chip has to have `ADDR` driven explicitly — the die itself has no pull-down, and TI's datasheet requires the pin to sit at `VDD`, `GND`, `SDA` or `SCL` rather than float.
* Most breakout modules already carry 10 kΩ pull-ups on `SDA`/`SCL`. If yours does not, add 4.7 kΩ from each line to `3V3`.
* Powering the ADS1115 from 5 V while driving I2C at 3.3 V is not reliable: its logic-high threshold is 0.7 × VDD = 3.5 V, which 3.3 V does not meet.
* The driver uses PGA ±4.096 V (125 µV per count), single-shot conversions at 128 SPS, and averages 16 samples per reading — about 150 ms per channel. After the nominal conversion time it polls the config register's `OS` bit until the conversion has finished, and gives up with `ADS1115 conversion did not complete in time` after about twice the nominal time. `A2` and `A3` are defined in the driver but unused.

#### pH probe — channel A1

The electrode sits in the sump. Its board is a high-impedance buffer: the BNC side must stay dry and clean, and the output is a plain analog voltage.

```text
ADS1115 / ESP32-S3                     pH interface board            Electrode

3V3 ─────────────────────────────────  VCC
GND ─────────────────────────────────  GND
ADS1115 A1 ──────────────────────────  Po (analog out)
                                       BNC ───────────────────────── pH electrode
```

Notes:
* `Po` idles near half the supply — roughly 1.65 V at `3V3` — for a pH 7 buffer.
* Three pH units move the output by about 0.18 V (59 mV per unit at 25 °C). The firmware rejects a calibration whose two buffer points sit closer than 30 mV, which is how a dead electrode or the same buffer measured twice is caught.
* Board polarity does not matter: the conversion accepts an acid point either above or below the neutral point.
* An electrode left in air gives a stable, meaningless voltage. Read it as "not measuring", not as a pH.

#### TDS probe — channel A0

This probe sits in the top-up tank, which has no temperature sensor — the compensation temperature is entered by hand (see [Probe calibration](#probe-calibration)).

```text
ADS1115 / ESP32-S3                     TDS interface board           Probe

3V3 ─────────────────────────────────  VCC
GND ─────────────────────────────────  GND
ADS1115 A0 ──────────────────────────  A (analog out, 0-2.3 V)
                                       Probe ─────────────────────── two-electrode TDS probe
```

Notes:
* Output spans 0–2.3 V. Through the conversion polynomial the rated 1000 ppm lands near 2.16 V, and the 2.3 V ceiling reads about 1121 ppm — readings above the rating are reported and flagged, not discarded.
* The polynomial is DFRobot's, derived for a board fed from 5 V. On `3V3` expect a scale shift; `tds_factor` corrects it against a reference solution and is set over the API, not recompiled.
* The probe has no polarity and is excited with AC, so it does not electroplate. It does not read anything useful in air: with the electrodes bridged by nothing, the board reports an open-circuit voltage, not a low concentration.

### Heater SSRs (Fotek SSR-40 DA)

Each heater is switched by its own solid-state relay on the mains side. The ESP32 drives only the relay's DC input.

```text
ESP32-S3                               SSR input side                Mains side

GPIO17 ──────────────────────────────  SSR 1  3 (+)                  1-2 ── tank heater (via outlet)
GND    ──────────────────────────────         4 (−)
GPIO18 ──────────────────────────────  SSR 2  3 (+)                  1-2 ── sump heater (via outlet)
GND    ──────────────────────────────         4 (−)
```

Notes:
* The GPIO drives the SSR input directly, with no transistor. Fit a 10 kΩ pull-down from each SSR input `3 (+)` to GND: during reset and boot the GPIO floats until the firmware drives it LOW after initialisation, and the pull-down keeps the SSR off in that window instead of relying on the input's LED path.
* 3.3 V sits at the bottom of the SSR-40 DA's 3–32 V input range. Run `RunMode::SsrProbe` (no WiFi or HTTP): it switches one channel at a time — tank SSR on for 2 s, off for 2 s, then the sump SSR — and identifies each heater in the log. If an OFF command fails, the probe retries that channel every 2 s before it can energize the next one. Confirm the input LED lights brightly and a mains-side load actually switches. If a clone stays dim or misses, drive the input through an NPN or logic-level N-MOSFET from 5 V instead.
* An SSR usually fails shorted, which keeps a heater on regardless of firmware. Keep each heater's own thermostat set 1–2 °C above the target as the last line of defence.
* Mount the SSRs on a heatsink: the triac drops about 1–1.5 V at load current.
* **Firmware safeguards.** A heater stays off when its own reading is unavailable or when either zone reports a valid temperature at or above `cutoff_celsius`, even under a manual ON override. If the other probe is unavailable, the heater still uses its own reading. The firmware switches the heater off once its temperature sample is 6 s old, however often telemetry is republished. A timed override ends on time, without waiting for the next reading. A GPIO write the driver refuses is reported as `fault: output_error`. If turning a heater off fails, the status keeps showing it as possibly on and the firmware retries OFF on every tick. Targets, hysteresis and the cutoff live in NVS and are set over `PATCH /api/heaters/settings`. Overrides live in RAM and expire on reboot.
* With the return pump confirmed running, a difference above 2 °C between the tank and sump probes for 10 continuous minutes turns both heaters off with `probe_divergence`, including under manual ON. A gap at or below 2 °C, loss of fresh pump confirmation, or readings missing for more than 30 s restarts the timer; shorter losses do not. Once tripped, both heaters stay off until fresh readings are within 1.5 °C with the return pump confirmed running. The timer and fault reset on reboot.
* Servicing: unplug a heater from its outlet before emptying the chamber it sits in, and keep it unplugged until the chamber is refilled. A manual OFF from the app is not a lockout: it lives in RAM, so a restart or power cut brings the heater back under automatic control, and a dry heater with water still below its probe may switch on.
* With both temperature probes missing at boot the controller still starts (API, pumps): both heaters stay off with `sensor_fault` and the firmware retries the 1-Wire bus every 5 s, backing off to once a minute, and checks the probes' power mode before trusting their readings again.
* Enable control with `components.heaters` in `crates/firmware/src/settings.rs`.

### Pump relay module (4-channel, 5 V, optocoupled)

One relay module switches the return pump, the UV lamp, the makeup pump and the drain pump. The ESP32 drives only the module's `IN` pins.

```text
ESP32-S3                               Relay module                  Load side

5 V    ──────────────────────────────  VCC
GND    ──────────────────────────────  GND
GPIO5  ──────────────────────────────  IN1   NC contact ── return pump
GPIO6  ──────────────────────────────  IN2   NC contact ── UV lamp
GPIO7  ──────────────────────────────  IN3   NO contact ── makeup pump
GPIO16 ──────────────────────────────  IN4   NO contact ── drain pump
```

Notes:
* Set the trigger jumper to **High** and leave the `JD-VCC`–`VCC` jumper in place. The `IN` pins are driven directly from the GPIOs — no resistors.
* The return pump and the UV lamp use the **NC** contacts, so they keep running while the ESP32 is dead or resetting. The makeup and drain pumps use the **NO** contacts and stand still in that case. The firmware inverts the coil for NC channels (`Contact` in `crates/firmware/src/adapters/outbound/relay.rs`), so `on` always means the device runs.
* Run `RunMode::RelayProbe` (no WiFi or HTTP) to verify the wiring: it energizes and releases each coil in turn every 2 s and logs `relay channel=… coil=…`.
* Enable control with `components.pumps` in `crates/firmware/src/settings.rs`.
* The relay pins are driven low once the firmware initialises the relay module (`components.pumps` not `Off`). With pump control and flood monitoring off, the pins float unless NVS contains a flood lockout. A stored lockout makes the firmware drive all four loads off at startup.

### Barrel relays (module 2)

The second four-channel module shares the ESP32 ground and uses the same 5 V supply, VCC/JD-VCC jumper and High trigger setting as the pump module. Wire all four loads to normally open contacts. Both inlet valves are normally closed and the booster sits upstream of the RO membrane.

```text
supply ─┬─ RO valve (GPIO40) ─ booster (GPIO41) ─ RO membrane ─┐
        └─ tap valve (GPIO42) ────────────────────────────────┴─ barrel
                                                                 mixer (GPIO47), TDS (A0)
```

`RunMode::RelayProbe` exercises the pump module first. On module 2 it opens RO, starts the booster two seconds later, stops the booster, closes RO, then cycles the tap valve and mixer individually. Verify GPIO40/41/42/47 through reset and the bootloader before connecting the loads.

### CO2 solenoid relay

A single-channel relay module switches the 24 V DC coil of the normally closed CO2 solenoid. Supply and jumper it like the [pump relay module](#pump-relay-module-4-channel-5-v-optocoupled): 5 V, trigger set to **High**. Unlike the pump module, its input needs a 10 kΩ pull-down.

```text
ESP32-S3                               Relay (CO2)                   Load side (24 V DC)

5 V    ──────────────────────────────  VCC
GND    ──────────────┬───────────────  GND
                     │
                 [10 kΩ]
                     │
GPIO2  ──────────────┴───────────────  IN    COM ── 24 V after Relpol #1 (sump minimum)
                                             NO  ── CO2 solenoid (NC) ── 0 V
```

The relay's `COM` is fed through Relpol #1, which the sump minimum float holds (see [float switches](#float-switches)):

```text
24 V DC ── #1 sump-min 11──14 ── COM, CO2 relay ── NO ── CO2 solenoid (NC) ── 0 V
```

Notes:
* The solenoid is normally closed and sits on the relay's **NO** contact, so a reset, a dead ESP32 or a missing supply leaves CO2 closed. `co2.contact` in `crates/firmware/src/settings.rs` (default `NormallyOpen`) tells the firmware which contact the valve is on, so `open` always means gas flows.
* The relay is on `GPIO2` because its input must not be pulled up after a reset. `GPIO39` (`MTCK`) comes out of reset with an internal pull-up of about 45 kΩ, which would pull the relay input up during startup, after a failed start and while firmware is being flashed. `GPIO2` is a plain input with no pull-up after reset, and it is not a strapping (`GPIO0`, `GPIO3`, `GPIO45`, `GPIO46`), USB (`GPIO19`/`GPIO20`) or octal-PSRAM (`GPIO33`–`GPIO37`) pin.
* Fit a 10 kΩ resistor from the relay module's `IN` to ground. It holds the input at 0 V until the firmware takes over the pin.
* The firmware opens the output as the first step of `main()`, before logging, the async runtime and the run-mode dispatch: it drives the pin low and then commands the valve closed for the configured `co2.contact`. This happens in every run mode, the diagnostic ones included, and whatever `components.co2` is set to.
* The Relpol contact is in series with the valve: a low sump closes CO2, also while the ESP32 hangs. Relay #2 on the same float cuts the return pump, the UV lamp, the drain and the sump heater at the same time. With `components.floats` running the firmware sees this float too and switches the return pump off, so CO2 also closes on `return_off`. Without it the firmware cannot see the float, and telemetry still shows `return` as on while the Relpol has cut it. Size the #1 contact for the inductive current of the CO2 relay coil path and the valve. The sump-max, reservoir-min and reservoir-max floats have no effect on CO2.
* Recommended: a flyback diode across the valve coil (for example a 1N4007, cathode to the positive terminal), unless the valve has one built in.
* Before connecting the valve, verify that the relay stays released through reset, the bootloader and a firmware flash.
* Enable control with `components.co2` in `crates/firmware/src/settings.rs`. The loop also needs `components.telemetry` running. Otherwise the valve is only held closed: the firmware logs `CO2 valve held closed but not controlled` at start (after `CO2 control needs running telemetry, the solenoid stays closed` when only telemetry is missing) and telemetry reports `co2.available: false`.
* What opens and closes the valve is described under [CO2 control](#co2-control).

### MOSFET outputs (D4184 modules)

D4184 40 V / 50 A MOSFET modules with a PC817 optocoupler on each input switch the 24 V loads. Four channels dim the RGBW main lighting, one switches the sump light, and two are reserved for the lid fans and a spare output.

```text
ESP32-S3                               MOSFET module input           Load side (24 V)

GPIO10 ──────────────────────────────  IN+   channel R                main light, red
GPIO11 ──────────────────────────────  IN+   channel G                main light, green
GPIO12 ──────────────────────────────  IN+   channel B                main light, blue
GPIO13 ──────────────────────────────  IN+   channel W                main light, white
GPIO14 ──────────────────────────────  IN+   sump light               sump chamber light
GPIO15 ──────────────────────────────  IN+   reserved                 lid fans (not controlled yet)
GPIO21 ──────────────────────────────  IN+   reserved                 spare
GND    ──────────────────────────────  IN−   (every module)
```

Notes:
* The optocoupler isolates the GPIOs from the 24 V side. A GPIO that floats during reset leaves the optocoupler dark and the MOSFET off, so the inputs need no pull-downs.
* The D4184 is a logic-level MOSFET, and the module drives its gate from the 24 V side; 3.3 V on the input is enough.
* RGBW share LEDC `TIMER0` at 1 kHz (`lighting.pwm_freq_hz`) with 12-bit resolution, on `CHANNEL0`–`CHANNEL3`. The PC817 needs tens of microseconds to switch off, so higher frequencies distort low brightness levels and heat the MOSFET. All four channels sit at 0 % once initialised.
* Before connecting the lighting, confirm on the bench that a high input switches the MOSFET on, then find the lowest brightness at which the strip still lights evenly at 1 kHz. Raise `lighting.pwm_freq_hz` only if the module stays linear at the new frequency.
* The sump light is a plain GPIO output, on or off. It is driven low at start unless `components.sump_light` is `Off`; then `GPIO14` floats, which the optocoupler turns into an off MOSFET.
* In `RunMode::Normal`, `GPIO15` and `GPIO21` are driven low as the very first startup step, before any component is initialised, and held there; the lid fans stay off until fan control exists. The diagnostic run modes leave them floating, which the optocoupler keeps harmless.
* With `components.lighting` set to `Running`, the lighting loop resolves the schedule, the active override and the stored palette every 30 s (`lighting.update_interval`), immediately after an override or the palette changes, and right after a timed override expires. It writes the outputs only when the levels change; a refused write is logged and retried on the next pass. Without a synchronised clock the schedule resolves to `off`.
* With `components.sump_light` set to `Running`, the sump light loop drives the output a moment after each API request, switches it off when a timed request expires, and retries a refused output write every 5 s. Until the loop has published, `available` is false.
* The supplied profile leaves `components.lighting` and `components.sump_light` `Off`. While the lighting loop is not running, telemetry reports `lighting.available: false` and the apps show lighting as unavailable instead of zero channel levels. `PUT /api/lighting/override` then answers `503` (`lighting control is not running`), which the apps show inside the override card.

### Floor flood probes

| Probe location | Isolated status contact | Alarm input |
|---|---|---|
| Under the makeup reservoir | Channel 1 | GPIO38 |
| Under the sump | Channel 2 | GPIO48 |

The detector is powered from its specified supply (24 V or 5 V). Its hardware interlock must interrupt the common +24 V feed to both normally closed solenoid valves whenever either zone trips, including while the ESP32 is powered down. Use a dedicated valve interlock contact, or a separate isolated pole per zone with the two valve poles in series. Size the switching contacts for the valves' DC inductive load.

The ESP32 needs **two independent dry status contacts**, one per probe. Each connects its input to ESP ground while the detector is healthy and the probe is dry. The internal pull-up reads an open circuit as an alarm, including a broken status wire. Select the module's operating mode and contact terminals for this behaviour and test loss of detector power. The 5 V or 24 V supply and the valve circuit must stay isolated from both GPIO inputs. A single changeover contact shares its common terminal and cannot serve both circuits.

In normal firmware set `components.flood` to `ComponentMode::Running` after commissioning. The supplied bench profile leaves it `Off`. Check the board revision before wiring: ESP32-S3-DevKitC-1 uses GPIO48 for the onboard RGB LED on v1.0 and GPIO38 on v1.1. Confirm both inputs reach valid high and low levels with the actual board. [Espressif board FAQ](https://docs.espressif.com/projects/esp-faq/en/latest/hardware-related/development-board.html)

The firmware samples the contacts every 100 ms. Either alarm stops return, UV, makeup and drain, even with barrel or pump automation disabled. A running fill or water transfer is interrupted. The dashboards show which zone is active, and a flood probes card shows both probes as dry or flooded and whether the pump lockout is latched. The pump lockout survives reboot when written to NVS. Once both probes report dry, acknowledge the alarm on the dashboard or send an authenticated `DELETE /api/flood/alarm`. If barrel automation recorded its own leak fault, also clear it via `DELETE /api/reservoir/fault` after the global lockout clears. With the ESP32 unpowered, the existing NC return and UV contacts revert to their energised-load state. Only the valve cutoff is independent of the controller.

### XKC-Y25 water-level sensors

Eight non-contact sensors read the water through the glass. Their outputs go to an MCP23017 GPIO expander at `0x20` on the [I2C bus](#i2c-bus); they share only the supply.

```text
MCP23017 (0x20)                        XKC-Y25 (×8)                  Mounted at

                     5 V ────────────  VCC (brown)
                     GND ────────────  GND (blue)
GPA0 ────────────────────────────────  OUT (yellow)                  sump mechanical chamber                     sump_mechanical
GPA1 ────────────────────────────────  OUT (yellow)                  sump biological chamber                     sump_biological
GPA2 ────────────────────────────────  OUT (yellow)                  sump chamber 5 (return pump), low           sump_pump
GPA3 ────────────────────────────────  OUT (yellow)                  main tank, overflow level                   main_tank
GPA4 ────────────────────────────────  OUT (yellow)                  makeup reservoir, bottom                    sump_reserve
GPA5 ────────────────────────────────  OUT (yellow)                  sump chamber 5, at the operating level      sump_return_level
GPA6 ────────────────────────────────  OUT (yellow)                  makeup reservoir, mid height                reservoir_ready
GPB0 ────────────────────────────────  OUT (yellow)                  makeup reservoir, top                       reservoir_full

A0, A1, A2 ── GND (address 0x20)
RESET ─────── 3V3
```

Notes:
* The firmware expects an open-collector output that pulls the line low over water (`level.polarity: ActiveLow` in `crates/firmware/src/settings.rs`). Every expander input has its internal 100 kΩ pull-up enabled, so no resistors are needed, and the 5 V supply never reaches the expander.
* Current MCP23017 silicon specifies `GPA7` and `GPB7` as output-only. The firmware drives both low and configures the other 14 pins as pulled-up inputs, so unused inputs never float. The sensor-to-pin map is `LEVEL_SENSOR_PINS` in `crates/firmware/src/board.rs`, checked at compile time against the input mask.
* `RESET` is active low and has no internal pull-up: it must be tied to `3V3` (most breakout modules do this on board). The firmware does not drive it.
* The expander is configured on its first read, not at boot, so the firmware starts without it: heaters, flood monitoring, CO2, HTTP and telemetry run, the levels stay unavailable and the pump and barrel controllers treat them as such. A failed configuration is retried after 1 s, then at doubling intervals up to 10 s, with no bus traffic in between.
* Every read is one transaction over `IODIR`, `IPOL`, `IOCON`, `GPPU`, `GPIO` and `OLAT`. When the configuration no longer matches (the chip reset and dropped its pull-ups, so the inputs float; `IPOL`, `IOCON` and `OLAT` must be zero and the rest must match), the sample is discarded, the configuration is written again and the debounce filters start over. Bits from a chip in that state never reach the filters, and bits of output pins never leave the expander.
* The sampler polls every 100 ms. A failed read publishes nothing and does not count as a sample: the last published levels age out after `level_stale`, and the pump and barrel controllers then treat the levels as unavailable. When readings resume after a gap of `level_stale` or more, the filters start over, so stale levels are never published as fresh. The first failure and the recovery are logged once each.
* `sump_return_level` sits in the return-pump chamber, the only chamber whose level moves with a top-off or a refill. It is the default refill-stop sensor. A sensor in a baffled chamber only gets wet once the whole sump has flooded above the baffles.
* `reservoir_ready` marks enough water for a water change, and `reservoir_full` a full reservoir. `sump_reserve` marks an empty reservoir and protects the makeup pump.
* Enable sampling with `components.water_level` in `crates/firmware/src/settings.rs`.
* The web dashboard opens with a 2×2 water level card: a schematic of the tank, the sump chambers and the makeup reservoir with every sensor at its mounting height and its state in words (wet, dry or faulty). With `components.floats` running, the four [float switches](#float-switches) are drawn below and above the sensors of the return chamber and the reservoir, each as up (green) or down (red, tripped). The two flood probes sit on the floor under the sump and the reservoir, dry or flooded. The water reaches a tripped maximum float, else the highest wet sensor, else a minimum float that reads ok. A chamber with a faulty sensor is hatched, and without readings the walls turn dashed and the card names the expander when it is unreachable or rejected. The small tiles fill the space next to the card; the CO2 card goes under it, or next to it on wide screens where that leaves fewer gaps. The mobile dashboard keeps the compact sensor chips.

### Float switches

Four float switches (sump minimum, sump maximum, reservoir minimum, reservoir maximum) cut loads through Relpol relays on their own, without the ESP32. Four more relays, one per float, only report the float to a second MCP23017 (`0x21`) on the [I2C bus](#i2c-bus). Every coil and float runs on 24 V DC with a flyback diode. A powered coil is the good state and loads hang on the `11`–`14` (normally open) contact, so a broken wire or lost 24 V cuts them.

| Relay | Float | Switches |
|---|---|---|
| #1 | sump minimum | 24 V `COM` of the CO2 relay |
| #2 | sump minimum | 230 V `COM1` (return), `COM2` (UV), `COM4` (drain) of the pump module, the sump heater SSR |
| #3 | reservoir minimum | 230 V to WAGO A: `COM4` (mixer) of the barrel module, `11` of #4 and `11` of #6 |
| #4 | reservoir maximum | 230 V after #3, spare |
| #5 | reservoir maximum | 24 V `COM1` (RO), `COM2` (booster), `COM3` (tap) of the barrel module |
| #6 | sump maximum | 230 V from WAGO A to `COM3` (makeup) of the pump module |
| S1–S4 | sump min, sump max, reservoir min, reservoir max | dry contact to `GPA0`–`GPA3` of `0x21` |

Coil side, 24 V DC. Each float closes while its level is good and powers its relays in parallel; every coil has a flyback diode (for example 1N4007, cathode to +24 V):

```text
+24 V DC ──┬── float sump-min ────┬── coil #1 ──┐
           │                      ├── coil #2 ──┤
           │                      └── coil S1 ──┤
           ├── float sump-max ────┬── coil #6 ──┤
           │                      └── coil S2 ──┤
           ├── float res-min ─────┬── coil #3 ──┤
           │                      └── coil S3 ──┤
           └── float res-max ─────┬── coil #4 ──┤
                                  ├── coil #5 ──┤
                                  └── coil S4 ──┴── 0 V
```

Load side, normally open contacts `11`–`14`:

```text
L 230 V (30 mA RCD, fuse)
 ├── #2 sump-min  11──14 ─┬── COM1 pump module ── NC ── return pump
 │                        ├── COM2 pump module ── NC ── UV lamp
 │                        ├── COM4 pump module ── NO ── drain pump
 │                        └── SSR sump heater (load side) ── sump heater
 └── #3 res-min   11──14 ── WAGO A ─┬── COM4 barrel module ── NO ── mixer
                                    ├── #4 res-max  11──14 ── spare
                                    └── #6 sump-max 11──14 ── COM3 pump module ── NO ── makeup pump

+24 V DC
 ├── #1 sump-min  11──14 ── COM CO2 relay ── NO ── CO2 solenoid (NC)
 └── #5 res-max   11──14 ── WAGO ─┬── COM1 barrel module ── NO ── RO valve
                                  ├── COM2 barrel module ── NO ── booster
                                  └── COM3 barrel module ── NO ── tap valve

N and PE go straight to the loads, never through a float relay.
```

Signal side, one dedicated relay per float (S1 sump-min to `GPA0`, S2 sump-max to `GPA1`, S3 res-min to `GPA2`, S4 res-max to `GPA3`):

```text
3V3 ── 1 kΩ ──┬── S 11──14 ── GND
              └── 1 kΩ ──┬── GPAx (MCP23017 0x21)
                         └── 100 nF ── GND
```

What each float leaves running:

| Float tripped | Cut in hardware | Still possible |
|---|---|---|
| sump minimum | return pump, UV lamp, drain, sump heater, CO2 | makeup pump, so a top-off can refill the sump |
| sump maximum | makeup pump | everything else |
| reservoir minimum | mixer, makeup pump, spare | RO, booster and tap, so the barrel can refill |
| reservoir maximum | RO, booster, tap, spare | mixer, makeup pump |

Notes:
* A closed contact reads as the good state, an open one as a tripped float. The firmware treats a chattering float as tripped.
* Mount from the bottom up. Sump, chamber 5: pump intake, minimum float, `sump_pump`, `sump_return_level`, the refill-stop sensor, maximum float, rim. Barrel: intake, minimum float, `sump_reserve`, `reservoir_ready`, `reservoir_full`, maximum float, rim. The floats then trip only when a level sensor has failed.
* Use terminal `14` (normally open) on every float relay; `12` would keep the load powered with the coil off. An unused `14`, like the spare on #4, can be live: insulate it.
* Check the combined coil current against the float contact (the sump minimum and reservoir maximum floats each drive three coils, the others two) and the contact rating of #2 and #3 against the loads they carry, motor inrush included. 230 V belongs behind a 30 mA RCD; keep it away from the 3V3 side.
* Enable sampling with `components.floats` in `crates/firmware/src/settings.rs` (default `Off`, which keeps the previous behaviour). The pin map is `FLOAT_PINS` in `crates/firmware/src/board.rs`.
* With `components.floats` running, the web and mobile dashboards show a float switches card: each float as ok or tripped, the level sensors that contradict a float, and the card turns degraded when a float has tripped, the floats lost their 24 V supply or cannot be read. Iron Vox alerts on the same states (see [Notifications](#notifications)).

### Pin map

| Peripheral | Pin(s) | Mode |
|---|---|---|
| DS18B20 1-Wire bus (tank + sump) | `GPIO4` | open-drain input/output, external 4.7 kΩ pull-up |
| I2C bus SDA | `GPIO8` | I2C0 at 100 kHz |
| I2C bus SCL | `GPIO9` | I2C0 at 100 kHz |
| pH electrode (analog front-end) | ADS1115 `A1` | single-ended, PGA ±4.096 V, single-shot 128 SPS |
| TDS probe (analog front-end) | ADS1115 `A0` | single-ended, PGA ±4.096 V, single-shot 128 SPS |
| XKC-Y25 — sump mechanical chamber | MCP23017 `GPA0` | input, expander pull-up, active-low |
| XKC-Y25 — sump biological chamber | MCP23017 `GPA1` | input, expander pull-up, active-low |
| XKC-Y25 — sump pump chamber | MCP23017 `GPA2` | input, expander pull-up, active-low |
| XKC-Y25 — main tank | MCP23017 `GPA3` | input, expander pull-up, active-low |
| XKC-Y25 — makeup reservoir, bottom (empty) | MCP23017 `GPA4` | input, expander pull-up, active-low |
| XKC-Y25 — sump return chamber, operating level | MCP23017 `GPA5` | input, expander pull-up, active-low |
| XKC-Y25 — makeup reservoir, mid height (ready for a water change) | MCP23017 `GPA6` | input, expander pull-up, active-low |
| XKC-Y25 — makeup reservoir, top (full) | MCP23017 `GPB0` | input, expander pull-up, active-low |
| Float — sump minimum | MCP23017 `0x21` `GPA0` | input, external 1 kΩ pull-up, closed (low) = good |
| Float — sump maximum | MCP23017 `0x21` `GPA1` | input, external 1 kΩ pull-up, closed (low) = good |
| Float — reservoir minimum | MCP23017 `0x21` `GPA2` | input, external 1 kΩ pull-up, closed (low) = good |
| Float — reservoir maximum | MCP23017 `0x21` `GPA3` | input, external 1 kΩ pull-up, closed (low) = good |
| MOSFET — main light, red | `GPIO10` | LEDC PWM, `TIMER0`/`CHANNEL0`, 1 kHz, 12-bit, 0 % once initialised |
| MOSFET — main light, green | `GPIO11` | LEDC PWM, `TIMER0`/`CHANNEL1`, 1 kHz, 12-bit, 0 % once initialised |
| MOSFET — main light, blue | `GPIO12` | LEDC PWM, `TIMER0`/`CHANNEL2`, 1 kHz, 12-bit, 0 % once initialised |
| MOSFET — main light, white | `GPIO13` | LEDC PWM, `TIMER0`/`CHANNEL3`, 1 kHz, 12-bit, 0 % once initialised |
| MOSFET — sump light | `GPIO14` | push-pull output, low at start unless `components.sump_light` is `Off` |
| MOSFET — lid fans (reserved) | `GPIO15` | push-pull output, held low in `RunMode::Normal` |
| MOSFET — spare (reserved) | `GPIO21` | push-pull output, held low in `RunMode::Normal` |
| Floor probe — under the reservoir | `GPIO38` | dry contact to ESP ground, internal pull-up, open = alarm |
| Floor probe — under the sump | `GPIO48` | dry contact to ESP ground, internal pull-up, open = alarm |
| Heater SSR — main tank | `GPIO17` | push-pull output, low at boot, drives the SSR input directly |
| Heater SSR — sump | `GPIO18` | push-pull output, low at boot, drives the SSR input directly |
| Pump relay IN1 — return pump (NC) | `GPIO5` | push-pull output, driven low once the relay module is initialised, drives the relay module input directly |
| Pump relay IN2 — UV lamp (NC) | `GPIO6` | push-pull output, driven low once the relay module is initialised, drives the relay module input directly |
| Pump relay IN3 — makeup pump (NO) | `GPIO7` | push-pull output, driven low once the relay module is initialised, drives the relay module input directly |
| Pump relay IN4 — drain pump (NO) | `GPIO16` | push-pull output, driven low once the relay module is initialised, drives the relay module input directly |
| Barrel relay IN1 — RO valve | `GPIO40` | active-high output, NO contact |
| Barrel relay IN2 — booster | `GPIO41` | active-high output, NO contact |
| Barrel relay IN3 — tap valve | `GPIO42` | active-high output, NO contact |
| Barrel relay IN4 — mixer | `GPIO47` | active-high output, NO contact |
| CO2 solenoid relay IN | `GPIO2` | push-pull output, driven low as the first step of startup in every run mode, external 10 kΩ pull-down, NO contact feeding a normally closed valve |

Board configuration lives in `sdkconfig.defaults`: 240 MHz, 8 MiB flash, octal PSRAM at 80 MHz, and a 128 KiB main-task stack (one `picoserve` connection costs roughly 78 KiB of stack on that task).

### Identifying the probes

The firmware addresses each DS18B20 by its ROM, so both ROMs must be known. Flip `run_mode` to `RunMode::RomDiscovery` in `crates/firmware/src/settings.rs`, flash, and watch the serial monitor: it runs a SEARCH ROM, prints every address it finds, and then loops printing a live reading per ROM. Hold one probe in your hand — the ROM whose temperature climbs is that probe. Paste the two addresses into `sensors.tank_rom` / `sensors.sump_rom` and switch `run_mode` back to `RunMode::Normal`.

### Probe calibration

Both analog probes need calibration before their readings mean anything. The stored defaults in `settings.rs` are only a starting point — treat a pH value as false until both buffer points have been captured.

**First contact with the hardware.** Set `run_mode: RunMode::AdcProbe` in `crates/firmware/src/settings.rs`, flash, and watch the serial monitor. It prints the raw count and the voltage for `A0` and `A1` every two seconds and starts nothing else — no WiFi, no HTTP — so a wiring fault cannot hide behind a network problem. A count stuck at `0` or `32767` means the input sits on a rail; `ADS1115 did not accept the config write` means nothing answers at `0x48`. Check `SDA`/`SCL` first — swapping them is the usual cause — then power, then whether anything pulls `ADDR` high: a jumper or solder bridge to `VDD` moves the module to `0x49` and the default address stops matching.

**Everything after that happens in the apps.** Switch `run_mode` back to `RunMode::Normal`, set `ph` and `tds` to `ComponentMode::Running`, flash, and open Settings in the mobile or web client. The calibration panel there shows the live probe voltage next to the derived reading and writes to NVS, so a calibration survives a reboot:

1. Put the pH electrode in a 7.00 buffer and wait until the panel stops reporting "settling" — it wants five consecutive samples within 2 mV, so about ten seconds. Press capture.
2. Rinse, repeat in a 4.00 buffer, press the other capture button.
3. Type the buffer temperature. There is no sensor in the beaker, so this value cannot be measured for you.
4. Enter the top-up tank temperature. Same reason: no sensor there either.
5. Put the TDS probe in a reference solution, enter its ppm, and the panel computes `tds_factor`. If the saved calibration is untrusted, the panel uses a factor-1 reference from `/api/probe`; the calibrated reading remains unavailable until the new factor is saved.
6. Save. The device validates the whole set and answers with what it actually stored.

The panel refuses to capture a point while the reading is still moving. That gate is not cosmetic: a point captured from a drifting electrode quietly corrupts every later pH reading until the next calibration.

### Debug mode

`run_mode: RunMode::Debug` in `crates/firmware/src/settings.rs` builds firmware that starts WiFi, HTTP, the sensors and telemetry but none of the control loops. Every output is switched by hand from the Debug screen in the apps or over `/api/debug`. The endpoints exist only in Debug firmware: `Normal` firmware answers `404` for `/api/debug`, and Debug firmware answers `404` for the `Normal` control routes (`/api/co2*` included). The read routes (`/api/telemetry`, `/api/events`, `/api/health`, `/api/probe`) and `GET /api/calibration` stay.

* **Outputs:** the four pump relays, the four barrel relays, both heater SSRs, the four RGBW channels, the sump light and the CO2 valve (`GPIO2`). The lid fans and the spare channel stay held low.
* **Boot:** every output is switched off and the interlocks are on. The return pump and the UV lamp sit on NC contacts, so circulation stops in Debug until you switch the return pump on by hand. Nothing is restored from or written to NVS; Debug only reads the calibration, `cutoff_celsius` and the CO2 `ph_floor` (the default when the CO2 settings are missing or unreadable). The CO2 loop does not run, so telemetry reports `co2.available: false`.
* **Time limits:** a switched-on output turns itself off after `debug.output_limit` (default 10 min), or `debug.heater_limit` for the heater SSRs (default 2 min). A request may ask for a shorter time with `duration_s`; `0` or a longer one is a `400`.
* **Interlocks** keep only the rules that protect the hardware and the water. A floor leak blocks every relay and SSR (`leak`); lights are never blocked. Level rules block like in `Normal` (`sump_low`, `sump_full`, `sump_high`, `tank_overflow`, `reservoir_empty`, `reservoir_full`); missing or stale level data blocks every level-dependent output (`levels_unavailable`). The UV lamp and the CO2 valve need the return pump running (`return_off`), the booster needs the RO valve open (`ro_valve_closed`), and the CO2 valve also needs a fresh pH reading (`ph_unavailable`) at or above `ph_floor` (`ph_low`). A heater needs a reading from its own probe (`temperature_unavailable`) and neither probe at or above `cutoff_celsius` (`over_cutoff`).
* **Floats:** with `components.floats` running, a tripped float blocks like in `Normal` but without the 30 s hold: sump min stops the return pump, UV, drain and the sump heater (`float_sump_min`); sump max and reservoir min stop the makeup pump; reservoir min stops the mixer; reservoir max (`float_reservoir_max`) stops both inlets and the booster. Unavailable floats block nothing, and the Relpol hardware cut-offs act regardless of the firmware.
* **Enforcement:** every `debug.interlock_interval` (1 s) the loop switches off any output a rule has started to block. Switching an output off is never blocked, and its dependents go first: UV and CO2 before the return pump, the booster before the RO valve.
* `PUT /api/debug/interlocks` with `{"enabled":false}` disables the interlocks until the next reboot; leak and float states are then only reported. Auto-off keeps working.
* **Watchdog and restart:** the `heartbeat` thread described under the pump safeguards supervises the debug loop, telemetry, the water levels and the floats, so a stalled loop restarts the board with every output off. A failed start or an ended task restarts the board, like in `Normal`. Debug firmware reports `system_health.last_reset` and `system_health.watchdog` like `Normal`, and Iron Vox alerts about an unexpected restart in Debug mode too.
* **Apps:** a Debug banner on every screen and a Debug screen and tab appear only while `run_mode` is `debug`. The lighting page, the calibration save button and the CO2 card and settings panel are locked, since Debug firmware has no routes for them. Iron Vox announces entering and leaving Debug mode on the `debug` topic, reminds every `DEBUG_REMIND_AFTER_H` hours (default 2) while it lasts, holds device-fault alerts in Debug and marks incidents raised in Debug in the history; a Debug session is an information incident and its reminders belong to it.

| Method | Path | Body | Purpose |
|---|---|---|---|
| `GET` | `/api/debug` | — | State of every output and the interlocks |
| `PUT` | `/api/debug/pumps/{return\|uv\|makeup\|drain}` | `{"on":bool,"duration_s"?:u32}` | Switch a pump relay |
| `PUT` | `/api/debug/reservoir/{ro_valve\|booster\|tap_valve\|mixer}` | same | Switch a barrel relay |
| `PUT` | `/api/debug/heaters/{tank\|sump}` | same | Switch a heater SSR |
| `PUT` | `/api/debug/rgbw/{red\|green\|blue\|white}` | `{"duty_percent":0-100,"duration_s"?:u32}` | Set one RGBW channel |
| `PUT` | `/api/debug/sump-light` | `{"on":bool,"duration_s"?:u32}` | Switch the sump light |
| `PUT` | `/api/debug/co2` | `{"on":bool,"duration_s"?:u32}` | Open or close the CO2 valve |
| `POST` | `/api/debug/all-off` | — | Switch every output off |
| `PUT` | `/api/debug/interlocks` | `{"enabled":bool}` | Enable or disable the interlocks |

Every success returns the full state. `400` is a bad `duration_s` or a `duty_percent` above 100; `404` an unknown output id; `409` means an interlock blocks the output and its body names the reason (for example `sump_low`); `500` means the output could not be driven, and the output then reports a `fault`. `all-off` tries every output and answers `500` if any stayed on.

## Key Features

* **Hexagonal, host-testable core:** `aquarium-core` holds the domain, the wire protocols (1-Wire/DS18B20, XKC-Y25 debouncing, ADS1115 registers, pH and TDS conversion, Influx line protocol) and the HTTP adapter behind ports, with no ESP dependency — `make test` runs the whole suite on the host target.
* **Shared-bus temperature sensing:** ROM search, per-ROM addressing, CRC validation, and rejection of implausible readings (NaN, the 85 °C power-on-reset value, out-of-range values).
* **Water level with fault detection:** eight XKC-Y25 inputs read through an MCP23017 expander and sampled at 10 Hz, debounced over a sample window, with flap detection that marks a chattering sensor faulty instead of acting on it.
* **pH and TDS on one external ADC:** an ADS1115 over I2C serves both probes; 16 averaged samples per reading at 16-bit resolution. pH goes through a two-point calibration with a nominal Nernst slope and sump-temperature compensation; TDS through DFRobot's polynomial with a hand-entered compensation temperature and a correction factor.
* **Calibration over the API, persisted in NVS:** buffer points, the top-up tank temperature and the TDS factor are set from the apps and survive a reboot. The write goes to flash before the value takes effect, so a calibration that cannot be stored is refused rather than silently lost at the next power cycle.
* **HTTP API + SSE:** a `picoserve` router guarded by HMAC request signing, with encrypted responses, serving telemetry snapshots, a live `text/event-stream` feed, a health probe, lighting override control, the lighting palette, the sump light, CO2 control, and pump control. An OpenAPI 3.1 document generated from the Rust types describes every route, and the web app serves it with Swagger UI at `/docs`.
* **Lighting:** an RGBW main light follows a seasonal schedule whose sunrise, daylight, sunset and moonlight colours live in NVS and are set over the API. Overrides take a profile (`off`, `sunrise`, `daylight`, `sunset`, `moonlight`) or explicit RGBW percentages, optionally time-boxed, and reach the outputs and telemetry immediately.
* **Sump light:** a 24 V light in the sump chamber, switched over the API with an optional auto-off time, independent of the main lighting schedule. The apps disable switching it on while its control reports `available: false`; switching it off stays possible.
* **CO2:** a normally closed solenoid on a relay opens for a daily window tied to the lighting schedule's sunrise and sunset, and closes on a pH latch, a manual lock, a leak, missing pH, flood-probe or telemetry data, unsupervised pump control, a stopped return pump, an overflowing tank, starved circulation or moving water. The pH latch and the manual lock live in NVS and survive a reboot; timed overrides last up to 4 h.
* **Makeup barrel.** The second relay module fills the barrel with RO or mixes RO and tap water to a target TDS. Telemetry includes the barrel state. InfluxDB receives snapshots in `aquarium_reservoir` and fill records in `aquarium_reservoir_fill`.
* **Pumps, UV, top-off and water changes:** four relay channels (return pump, UV lamp, makeup pump, drain pump) with water-level interlocks, cron-scheduled or on-demand top-offs and water changes, OFF overrides, runtime counters, and checkpoints in NVS so an interrupted operation resumes after a restart.
* **InfluxDB 2.x export:** optional, compile-time gated on the `INFLUX_*` variables being present. Snapshots are buffered and batched, with bounded retry backoff, on a dedicated worker.
* **Component modes:** every subsystem (WiFi, HTTP, telemetry, temperature, water level, pH, TDS, Influx, heaters, pumps, flood, reservoir, lighting, sump light, CO2, health) is independently `Off` / `Initialized` / `Running`, so peripherals can be brought up without being wired into the runtime — useful when bisecting a hardware fault. With `water_level` set to `Initialized`, the firmware tries to configure the expander once at boot and never stops the boot when it does not answer.
* **Restart after a failed start:** in the normal run mode, any error that stops the startup, or the end of every controller task, is logged and followed by a restart after 10 s, so the controller never sits dead until a power cycle. The diagnostic run modes (`RomDiscovery`, `AdcProbe`, `SsrProbe`, `RelayProbe`) stop without restarting, to keep the bench log readable.
* **Secrets that do not leak:** credentials and the API keys are wrapped in a `Secret` newtype whose `Debug`/`Display` redact the value.

## Installation

### Requirements
* The Espressif Rust toolchain 1.97.0.0 — `espup install --toolchain-version 1.97.0.0` + `. ~/export-esp.sh` (`rust-toolchain.toml` selects the `esp` channel, `rust_ci.yml` pins the same version). Newer toolchains nest cargo's build script out dirs one level deeper, which breaks the relative partition table path in `sdkconfig.defaults`
* `ldproxy` and `espflash` (`cargo install ldproxy espflash`)
* `python3` and `make`
* An ESP32-S3 with 8 MiB flash and PSRAM, on `/dev/ttyACM0` (override with `PORT=`)
* Node 22+ with `corepack enable`, for the mobile client (yarn 4 is pinned in `package.json`)

A ready-made environment is also provided in `.devcontainer/` if you would rather not install the toolchain locally.

### Build and Installation

```bash
git clone https://github.com/robertmon-dev/aquarium-controller.git
cd aquarium-controller

make env-example   # writes a .env skeleton with freshly generated API keys
$EDITOR .env       # fill in WIFI_SSID and WIFI_PASS; set WIFI_AUTH if your router has no WPA3
make flash         # build release, flash the board, attach the serial monitor
```

`make` with no target prints every available recipe.

### Other useful targets
* `make build` / `make build-debug` — build the firmware without flashing
* `make monitor` — attach the serial monitor without reflashing
* `make size` — measure the real image against the `factory` partition and warn when headroom drops below 15%
* `make partitions` — dump the partition table ESP-IDF actually generated, to confirm it matches `partitions.csv`
* `make smoke IP=192.168.1.50` — end-to-end probe of a flashed device (signing, read-only key, telemetry, SSE, lighting override lifecycle, sump light)
* `make telemetry IP=...` / `make events IP=...` — pretty-print one snapshot, or follow the decrypted SSE stream; both sign through `scripts/device-request.mts`
* `make token` — print a fresh set of `API_TOKEN`, `API_READ_TOKEN`, `IRON_VOX_TOKEN` and `IRON_GUARD_TOKEN` (reserved for Iron Guard, nothing reads it yet)
* `make env-tokens` — write the keys that are missing or empty in `.env`, keeping the ones already set
* `make erase` — wipe the whole flash, NVS included
* `make erase-nvs` — wipe only the NVS partition; the service step when the firmware reports the partition as unusable
* `make clean` / `make clean-idf` — drop cargo artifacts, or also the ESP-IDF build tree
* `make types` — regenerate the TypeScript contract from the Rust DTOs
* `make types-check` — regenerate it and verify the mobile client still type-checks against it
* `make openapi` — regenerate `packages/api-client/openapi.json` from the Rust routes (runs the OpenAPI tests first)
* `make openapi-check` — fail when the committed OpenAPI document is stale
* `make app-install` / `make app-start` — install JavaScript dependencies, start the Expo dev server
* `make js-lint` / `make js-test` — lint and test the JavaScript workspaces

## Configuration

### Environment Variables

Secrets are compiled into the firmware (`env!` / `option_env!`), so they are read from `.env` at **build** time — changing them requires a rebuild and reflash. `.env` is gitignored; `make check-env` runs before every build and fails early if anything required is missing.

```bash
WIFI_SSID="<network name>"
WIFI_PASS="<network password>"
WIFI_AUTH=wpa3                         # wpa3 (default), wpa2wpa3, wpa2
API_TOKEN="<control key: every route>" # make token prints a fresh set
API_READ_TOKEN="<read key: GET routes and /api/events only>"
IRON_VOX_TOKEN="<key for Iron Vox writes>"

# Optional: telemetry export to InfluxDB 2.x.
# All four must be set, or export stays off and the firmware builds as before.
INFLUX_URL="http://192.168.1.10:8086"
INFLUX_ORG="<org>"
INFLUX_BUCKET="<bucket>"
INFLUX_TOKEN="<influx api token>"
```

`API_TOKEN` and `API_READ_TOKEN` are not bearer tokens: they are HMAC keys that never travel over the network (see [Authentication](#authentication)). The read key serves Iron Vox's polling, so a leaked Iron Vox cannot steer the aquarium. `IRON_VOX_TOKEN` is a separate key that protects Iron Vox's own write routes; the firmware does not use it. `WIFI_AUTH` selects the Wi-Fi security mode, see [Wi-Fi](#wi-fi). `make check-env` fails on an unknown `WIFI_AUTH` and when `API_READ_TOKEN` is missing.

To rotate a key, edit `.env`, then rebuild and reflash the controller (keys are compiled in) and enter the new value in every app. For `IRON_VOX_TOKEN` also run `make stack-up`.

#### Backups

`iron-guard` keeps encrypted restic backups of PostgreSQL and InfluxDB once
`RESTIC_PASSWORD` is set; see [`docker/README.md`](docker/README.md#backups).

#### Notifications

Iron Vox sends an alert when telemetry stops arriving and another when it
returns, by email, SMS, phone push and browser push. With `DEVICE_URL` set it
reads the controller directly, stores telemetry snapshots in PostgreSQL and also
alerts on leaks, water temperature, the CO2 pH latch and faults of the heaters,
water circulation, float switches, automation and controller storage. A tripped
float names the float; all four tripped at once is reported as lost float power
instead; unreadable floats wait the usual confirmation time; a level sensor that
contradicts its float names the sensor. Iron Vox also alerts when the
temperature probes stop responding: the tank probe, the sump probe or both at
once (the 1-Wire bus). Probes disabled with `components.temperature` do not
alert. Each flood probe raises its own leak incident ("Leak · under the barrel" or "under the sump") that closes once that floor has stayed dry, and a latched pump lockout is a separate critical incident on the `leak` topic that stays open until the lockout is released on the dashboard. Against older firmware without probe readings Iron Vox keeps the single leak incident. It also alerts when the controller restarted unexpectedly: after a panic, a watchdog (naming the stalled loop) or a brownout. A power-on or a software restart sends nothing. The alert is sent once per boot, also in Debug mode, and opens an incident that is closed at once. Iron Vox records each `boot_id` in `device_boots` (migration `0009`) together with the alert, so a restart of Iron Vox does not repeat it; the first deployment with an empty table alerts once if the current boot was unexpected. The topic is `restarts`, on by default except for SMS. Alerts are grouped into incidents: a problem opens one, its end closes
it, and the history shows when it started and ended, how severe it was
(critical, warning or information) and, for water temperature, its peak. Web and
mobile list active incidents with how long they have lasted and a link to the
screen that helps diagnose them, and the closed ones by day with a severity
filter; both can mark incidents as read or archive them. The web app shows a
toast when an incident opens and when it resolves. After a restart Iron Vox
picks up the open incidents instead of alerting about them again. The first
start after upgrading from the flat notification history may send a genuine
"resolved" notice for an incident whose condition ended while Iron Vox was not
running. Fault incidents carried over by the migration stay under Active until
the controller reports its faults again, for example while it is in Debug mode
or telemetry is missing. Its settings live in `docker/.env` and are described in
[`docker/README.md`](docker/README.md). With `DEVICE_URL` set it polls the controller with the read key (`API_READ_TOKEN` from the root `.env`), and its own write routes need signatures made with `IRON_VOX_TOKEN`; it never sees `API_TOKEN`.

The mobile app needs two variables at bundle time:
`EXPO_PUBLIC_IRON_VOX_URL=http://<stack-host>:8080` and, unless `app.json`
carries `extra.eas.projectId`, `EXPO_PUBLIC_EAS_PROJECT_ID`. Phone push needs a
development or release build; on Android it also needs FCM credentials
configured for the EAS project. Expo Go does not receive remote push on
Android. Android release builds block cleartext HTTP by default and `app.json`
has no setting that allows it, so an `http://` stack URL is expected to fail
there (not verified on a device).

Registering a phone in the app's settings screen requires the Iron Vox token, which the device form takes as an optional "Iron Vox token" field.
Unregistering also retries the removal of earlier tokens that could not be
removed before.

### Firmware settings

Everything that is not a secret is a `const` in `crates/firmware/src/settings.rs`, evaluated at compile time: per-component modes, the HTTP port (`80`), connection limit and SSE keepalive, sampling intervals, the two DS18B20 ROM addresses, the target temperature, the ADS1115 front-end (address, gain, data rate, sample count, channel assignment), and the water-level polarity and debounce/flap windows.

`heaters.divergence.celsius` (default 2 °C) and `heaters.divergence.duration` (default 600 s) configure the probe disagreement check. Its release threshold is 0.5 °C below the configured difference.

`Settings.timezone` (a POSIX TZ string, default `CET-1CEST,M3.5.0,M10.5.0/3`) sets the local time used by the lighting schedule and the pump cron schedules.

`lighting.pwm_freq_hz` (default 1 kHz) sets the RGBW PWM frequency and `lighting.update_interval` (default 30 s) how often the lighting loop re-evaluates the schedule. The palette defaults in `LightingPalette::DEFAULT` apply only while NVS holds no palette.

`co2.contact` (default `NormallyOpen`) names the relay contact the CO2 valve is wired to. `co2.snapshot_stale` and `co2.ph_stale` (both 10 s) set how old the last telemetry snapshot and the last pH measurement may get before CO2 closes, and `co2.stale_check` (1 s) how often the CO2 loop re-checks them; it also keeps the loop's watchdog heartbeat moving, so it has to be shorter than `watchdog.fast_budget`, which a compile-time assertion enforces. `co2.defaults` (`Co2Settings::DEFAULT`) applies only while NVS holds no CO2 settings.

`watchdog.check` (default 2 s) is how often the `heartbeat` thread judges the loops, and `watchdog.timeout` (10 s) the ESP-IDF task watchdog it feeds. `watchdog.fast_budget` (2 s) is the silence allowed to the fast loops, `watchdog.telemetry_budget` (10 s) the one for telemetry, and `watchdog.sump_light_beat` (10 s) how often the sump light loop wakes to beat; its budget is twice that. The lighting budget is twice `lighting.update_interval`. `watchdog.stack_size` (16 KiB) is the stack of the `heartbeat` thread, allocated in PSRAM. Compile-time assertions keep every loop period shorter than its budget, every budget at least as long as `watchdog.check`, and `watchdog.check` shorter than `watchdog.timeout`.

Calibration is the exception: `sensors.calibration` holds only the **defaults used when NVS is empty**. Once a calibration has been written over the API it comes from flash, and editing the constants no longer changes what the device uses. `make erase` wipes NVS — and with it both the calibration and the stored WiFi credentials.

The firmware never erases NVS on its own. If the partition cannot be opened (for example `ESP_ERR_NVS_NO_FREE_PAGES` or `ESP_ERR_NVS_NEW_VERSION_FOUND` after a firmware change), it leaves the data untouched, logs the error code on the serial console every 30 s, and boots in a degraded mode: heaters regulate on the `settings.rs` defaults, pH and TDS readings are unavailable, settings writes fail (`503` for the barrel), pump overrides are refused (`503`), pump and barrel automation stay stopped with their relays released, and CO2 starts with the manual lock on, which cannot be lifted until NVS works again, so the valve stays closed. To recover, read out anything worth keeping, then run `make erase-nvs` (or `espflash erase-parts --partition-table crates/firmware/partitions.csv nvs`) and reflash or restart; settings, calibration, pump schedules and WiFi data start from scratch.

#### Unreadable NVS records

A single record that cannot be read is handled apart from an unusable partition. A record that fails to read ("unreadable") is read again before every write to it, settings and calibration records also every 10 s while their loop or screen asks for them, and while that read keeps failing the write is refused, so nothing the controller has not seen is ever overwritten. A record that reads but does not decode, fails validation or exceeds its size limit ("damaged") cannot be recovered, and the next write replaces it.

`system_health.storage_records` lists the unreadable or damaged records tracked by the controllers. Each entry has a `record` key and a `state` of `unreadable` or `damaged`. The list appears in snapshots, SSE and `/api/health`, and the web and mobile dashboards warn when it contains entries. InfluxDB reports the count as `aquarium_health.storage_faults`, including zero when the list is empty. Older firmware omits these fields.

| Record | Unreadable or damaged at boot | Writes |
|---|---|---|
| `cal_rec` | pH and TDS readings are unavailable, with raw voltages still visible at `/api/probe`. Missing pH blocks CO2 (`ph_unavailable`), and missing TDS blocks barrel mixing (`tds_unavailable`) | a successful read restores the stored calibration. After damage, saving the pH buffer settings or `tds_factor` restores that probe only, including across restarts |
| `heat_rec`, `light_rec`, `res_cfg`, `co2_settings` | the module runs on the `settings.rs` defaults until a later read succeeds (CO2 also starts manually locked and stays locked) | a settings `PATCH` is refused (`500`, or `503` for the barrel) while the record stays unreadable; once it reads again, the patch lands on the stored settings |
| `res_rt` | barrel runtime counts from zero | an unreadable record is not written; once it reads again, the stored seconds plus the time counted meanwhile are written. A channel reset in the meantime stays at its new count, and is lost if the board restarts first |
| `pump_cfg` | the pumps run on the `settings.rs` defaults | a settings `PATCH` is refused (`500`) while the record stays unreadable; once it reads again, the patch lands on the stored settings |
| `pump_hold` | the return pump and the UV lamp are held off until safe level readings return | the release is retried until stored |
| `pump_ovr` | no stored override applies, the pumps follow the levels | setting or clearing an override works at once and is stored when the record reads again; a stored override then fills only a channel untouched since boot and is skipped once expired. A change made meanwhile is lost if the board restarts first |
| `pump_op` | top-offs and water changes are refused (`423`, `storage_unavailable`) until the record reads again; an interrupted operation found then is stored as suspended before manual resume is allowed | cancellation returns `503` until the checkpoint can be checked and cancellation recorded |
| `pump_last` | water changes are refused (`423`, `storage_unavailable`) because `min_water_change_gap_h` cannot be checked; top-offs run | the history is merged and newer entries win. If a water change finished before the restart is still waiting to be archived, top-offs are refused too (`503`) until the record reads again |
| `pump_rt` | pump runtime counts from zero and is not written | once the record reads again, the stored counters plus the time counted meanwhile are written; a channel reset meanwhile stays reset |
| `flood_alarm` | the flood lockout is latched | — |
| `pump_drain` | the system counts as drained: see [Full drain and full fill](#full-drain-and-full-fill) | the flag is rewritten until stored |

The pump loop retries an unreadable pump record every 10 s. Settings changes, overrides, operation starts and the scheduled windows retry it at once.

Barrel control is opt-in. Set `components.reservoir`, `water_level`, `tds` and `telemetry` to `Running` and keep NVS available. In `Initialized` the barrel relays stay LOW. A running barrel controller also requires active watchdog supervision to energize an output.

## HTTP API

Error bodies are plain text, except the `423` of the full drain and fill routes, which is JSON. Every response to a signed request is encrypted (see below); this describes the decrypted body.

### Authentication

The controller speaks plain HTTP, so nothing secret travels in the clear: a request carries a signature made with the key, and the answer is encrypted with a key derived from it. The practical way to talk to the device is [`scripts/device-request.mts`](scripts/device-request.mts), which reuses the api-client's implementation, or the `make` targets built on it:

```bash
make telemetry IP=192.168.1.50

IP=192.168.1.50 API_TOKEN=<control key> node --import ./scripts/register-ts-resolver.mjs \
  scripts/device-request.mts PUT /api/co2/override '{"state":"on","duration_s":1800}'
```

The script takes `IP`, `API_TOKEN` (or `DEVICE_KEY` to override it), an optional `--status` that prints only the HTTP status, a method, a path and an optional JSON body. `GET /api/events` streams decrypted events.

What a client has to do, for anything that is not the script:

* **Read the clock.** `GET /api/auth/clock` is the one route that needs no signature and answers `{"boot":"<16 hex>","now":<seconds since boot>}`. Freshness is judged on this monotonic clock, not on SNTP, so the API works without internet. A reboot changes `boot` and voids every captured request.
* **Sign every other request**, including `/api/events`, with two headers:

  ```
  Authorization: AQ1 boot=<hex>, ts=<s>, nonce=<hex>, sig=<hex>
  Content-Digest: sha-256=<hex>
  ```

  `ts` is the device's seconds since boot, `nonce` is 16 random bytes (32 lowercase hex characters), `Content-Digest` is the SHA-256 of the body (of the empty string when there is none), and `sig = HMAC-SHA256(key, canonical)` in lowercase hex, with the `canonical` string `AQ1\nMETHOD\nTARGET\nboot\nts\nnonce\ndigest`. `TARGET` is the path plus `?query` exactly as sent. The device checks the digest against the bytes it received and answers `400` when the body was swapped.
* **Stay within ±30 s** of the device clock, and never reuse a nonce. A request whose signature is valid but whose `boot` or `ts` is off gets `401 stale`: read the clock again and retry once. A repeated nonce gets `401 replayed`. When the nonce cache is full of live entries the device answers `503`.
* **Mind which answers are plain.** A missing or wrong signature gets a plain `401 unauthorized`. Anyone on the network can forge that, so a client must not retry on it: for a write it means that the outcome is unknown. `stale` and `replayed` are sealed, so only a holder of the key can produce them.
* **Decrypt the answer.** The body of a signed request's response is `application/octet-stream`: `nonce(12) || ChaCha20-Poly1305(status(2) || body) || tag(16)`, under `HKDF-SHA256(key, salt = empty, info = "AQ1 response")`, with `AAD = "AQ1 response\n" || request nonce`. The status travels inside the ciphertext and is the only one to act on; a `204` arrives as `200` on the wire because such a status cannot carry a body. A response that does not open is a forgery.
* **Open events one by one.** On `/api/events` each `telemetry` event's `data:` is the base64 of the same frame, with `AAD = "AQ1 event\n" || request nonce || seq` (`seq` a big-endian u32 counting from 0). A gap in `seq` or a frame that does not open ends the stream. Keep-alive comments are plain and prove nothing: clients reconnect when no sealed event has opened for 15 s.

Plain on the wire are only the `OPTIONS` preflights, the clock and the `401 unauthorized`.

`API_TOKEN` is the control key and may call every route. `API_READ_TOKEN` may call `GET` routes and `/api/events`; any other method gets `403`. Iron Vox polls with the read key. The old `Authorization: Bearer` header and the `?token=` fallback on `/api/events` are gone, without a replacement.

Known limitation: a `503` does not consume the nonce, so someone who captured the refused request could replay it once the cache has room, within the 30 s window. Filling 512 entries in a minute takes far more than real traffic.

**Migrating from bearer tokens.** Old clients get `401`. Add `API_READ_TOKEN` and `IRON_VOX_TOKEN` to `.env` (`make env-tokens` writes the missing ones), reflash the controller, update the web and mobile apps, enter the Iron Vox token in each device's settings, set `IRON_VOX_TOKEN` and `API_READ_TOKEN` for the Docker stack and run `make stack-up`.

### Wi-Fi

`WIFI_AUTH` is read at build time and sets what the controller accepts from the router:

| `WIFI_AUTH` | security | protected management frames |
| --- | --- | --- |
| `wpa3` (default) | WPA3-SAE only | required |
| `wpa2wpa3` | WPA2/WPA3 transition mode | optional |
| `wpa2` | WPA2-PSK | off |

The default is strict on purpose: a device that also accepts WPA2 can be lured to a rogue access point that downgrades it. **A router without WPA3 needs `WIFI_AUTH=wpa2wpa3` (or `wpa2`), or the controller will not join.** An unknown value fails the build.

The controller sets its Wi-Fi country to PL, so it scans channels 1–13. ESP-IDF's default world-safe mode stops at channel 11 and never sees a router that picked 12 or 13. Every disconnect is logged with its ESP-IDF reason code; `201` means the SSID was not seen at all, `210`/`211` that it was seen but did not meet `WIFI_AUTH`.

### Network

Put the controller on its own SSID or VLAN, with a firewall that lets only the server running the Docker stack and the phones reach port 80. Signing and encryption protect the API itself; denial of service (deauthentication, traffic floods) cannot be stopped in software.

The reference for every route, body, status code and refusal is the OpenAPI 3.1 document [`packages/api-client/openapi.json`](packages/api-client/openapi.json), generated from the Rust routes and types. The web app renders it at `/docs` with Swagger UI; with a device configured in Settings, every operation there runs against the controller, signed with the configured token, and shows the decrypted answer. After changing a route or a DTO, run `make openapi` and commit the file; `make openapi-check`, part of `make ci`, fails while it is stale.

* **system** — `/api/health`: uptime, WiFi RSSI, free heap, the lowest free stack of the main task since boot, the reason for the last restart and the state of the loop watchdog (see the pump safeguards). Web and mobile show the signal in a badge: green from -50 dBm, blue to -60, orange to -70, red below.
* **telemetry** — `/api/telemetry` and the `/api/events` SSE stream: the snapshot described below.
* **calibration** — `/api/calibration` and `/api/probe`: pH and TDS calibration stored in NVS, and the raw probe voltages it is based on.
* **lighting** — `/api/lighting/*` and `/api/sump-light`: overrides, the palette, the monthly schedule preview and the sump light.
* **heaters** — `/api/heaters/*`: status, thermostat settings and overrides.
* **pumps** — `/api/pumps/*`, `/api/water-change/*`, `/api/full-drain/*`, `/api/full-fill/*` and `/api/flood/alarm`: channels, settings, overrides, top-offs, water changes, the full drain and fill, and the flood lockout.
* **reservoir** — `/api/reservoir/*`: barrel status, settings, overrides, manual fills and the fill fault.
* **co2** — `/api/co2/*`: valve status, settings, override, manual lock and pH latch.

```bash
make telemetry IP=192.168.1.50

set -a; . ./.env; set +a; export IP=192.168.1.50
device() { node --import ./scripts/register-ts-resolver.mjs scripts/device-request.mts "$@"; }

device PUT /api/lighting/override '{"target":{"profile":"moonlight"},"duration_s":600}'
device PUT /api/co2/override '{"state":"on","duration_s":1800}'
device POST /api/water-change '{"drain_s":300,"settle_s":30,"refill_s":420}'
```

Targets range from 15–32 °C and hysteresis from 0.1–2.0 °C. The shared cutoff must sit above both targets and at or below 35 °C. Even under a manual `on`, the heater stays off if its own reading is missing or either zone reaches the cutoff. Its status reports the reason. Overrides live in RAM. With `components.heaters` stopped, the API still accepts overrides and reports the heater as `unavailable`.

Pump safeguards: a dry `sump_pump` chamber stops the return pump and the UV lamp, which restart once it has been wet for 30 s. The lockout holds through a gap in the readings: after a dry reading the return pump stays off until readings return and the sump has been wet for 30 s. A harness judged unplugged or shorted is a fault with an unknown state, so the lockout does not hold the return pump off during it. Missing water-level data stops the makeup and drain pumps. A wet `main_tank` sensor ends refilling with the result `overflow`, which counts as a success unless the refill is graded `incomplete`.

* **Water-change sequence:** the return pump and the UV lamp stay off while draining and settling (`blocked_by: water_change` on the return pump, `return_off` on the UV), so no water is moved up while the drain pump, which sits in the sump, draws from it. Only the water above the overflow weir runs down from the tank, so a water change can take no more than the sump holds above `sump_pump` (set `sump_buffer_l`). After `drain_s` of drain-pump time the controller requests OFF. The settling timer starts after a successful OFF command. While the last known drain output is on, delays switching it off count toward drain runtime. While refilling, the makeup pump fills the sump and the return pump moves the water to the tank in batches: it stops when `sump_pump` goes dry and restarts after 30 s wet, until the tank is back at the overflow weir. A resumed water change that was draining or settling keeps the return pump off. Starting either water mover requires a successful OFF command to the other mover in the same control cycle, and the drain also requires a successful OFF command to the return pump.
* **Doubtful readings:** missing level readings, an empty or faulty `sump_reserve`, an overflow reported only by faulty sensors, and a contradicted `sump_return_level` stop the pumps concerned at once but end the running operation only after 30 s without a break (`aborted`, `reservoir_empty`, `overflow`, `aborted`). The operation carries on if the readings recover sooner. Missing readings count in every phase, the others only while refilling. A healthy wet overflow or stop sensor still ends the refill at once.
* **Refill-stop sensor:** `refill_stop_sensor` (`sump_return_level`, `sump_mechanical`, `sump_biological` or `null`, default `sump_return_level`) names the sump sensor that marks a full sump. While it is wet, or faulty, the makeup pump is blocked (`sump_full`), a refill ends with the result `sump_full` (a success, like `overflow`, unless graded `incomplete`), and a top-off does not start (`423`). A `sump_return_level` that contradicts a dry `sump_pump` (see sensor plausibility) is not trusted either way: it blocks starts and resumes (`levels_unavailable`) and aborts an active refill that stays contradicted for 30 s. A water-change refill ends on `sump_full` only after the makeup pump has run in that phase: the sump starts the refill flooded by the water that drained back while the return pump was off, so the refill waits until the return pump has lowered the return chamber, and the next `sump_full` ends it. In a `PATCH`, leaving the field out keeps it and `null` clears it. Settings stored without the field load with the default. A stored `null` stays cleared.
* **Reservoir ready:** a water change, scheduled or over the API, starts only while `reservoir_ready` is wet and not faulty (`423`, `blocked_by: reservoir_low` on a skipped window). A top-off needs only `sump_reserve`, and resuming an interrupted water change does not check `reservoir_ready`. `reservoir_full` has no control effect and is reported in telemetry only.
* **Reservoir volume:** `reservoir_ready_l` (1–10000 L or `null`, default `null`) is the water the reservoir holds above the `sump_reserve` empty sensor when `reservoir_ready` is wet. With both `reservoir_ready_l` and `flow_lph.drain` set, a water change whose planned drain `drain_s` × `flow_lph.drain` / 3600 exceeds `reservoir_ready_l` is refused: over the API with `400` ("the planned drain exceeds the water the reservoir holds"), and as a schedule window with `400` on the `PATCH` that saves it. A `PATCH` that changes the flow rate or the volume so that a stored window no longer fits is refused the same way. With either value unset there is no check, so a drain larger than the reservoir ends the refill with `reservoir_empty` and leaves the tank short. Setting both is strongly recommended. In a `PATCH`, leaving the field out keeps it and `null` clears it.
* **Sump buffer:** `sump_buffer_l` (1–1000 L or `null`, default `null`) is the water between the operating level of chamber 5 and the `sump_pump` sensor. Measure it on the finished sump: pump the return chamber down until `sump_pump` reads dry, then add measured water back to the operating level. With both `sump_buffer_l` and `flow_lph.drain` set, a water change whose planned drain `drain_s` × `flow_lph.drain` / 3600 exceeds `sump_buffer_l` is refused like one that exceeds `reservoir_ready_l` (`400` over the API, and on the `PATCH` that would store such a window). A water change that stays within the buffer and then fails leaves the sump short but the return pump running. In a `PATCH`, leaving the field out keeps it and `null` clears it.
* **Refill timeout:** a refill phase (a top-off, or the refill of a water change) ends with the result `refill_timeout`, a failure, once it has lasted longer than `max(2 × refill_s, refill_s + 300)` seconds of controller time, even if the makeup pump never ran. This catches a refill-stop sensor stuck wet, which would otherwise keep the makeup pump blocked, the refill waiting forever and every other operation refused with `409`. The budget counts time the refill was stalled for any reason, including a return pump override, but not time the controller was off: the elapsed refill time is stored in the checkpoint, and a resumed refill continues from it. The result shows up in `last_top_off` / `last_water_change` and in the Influx `aquarium_pump_operation` point as `result=refill_timeout`.
* **Drain timeout:** a water change whose drain has not reached `drain_s` of drain-pump time within `max(2 × drain_s, drain_s + 300)` seconds of controller time ends with the result `drain_timeout`, a failure. This catches a drain that never starts, for example while a failed OFF command on the makeup pump keeps the interlock closed. The return pump and the UV lamp restart once the levels allow it, and a drain that never ran does not count towards `min_water_change_gap_h`.
* **Level outage after a drain:** losing the level readings during a water change, or within 30 min after one that did not finish as `completed` or `sump_full`, holds the return pump and the UV lamp off (`levels_unavailable_after_drain`) until safe readings return. The hold is stored in NVS (`pump_hold`) and survives a reboot, however long the outage. If either the current time or the finish time is unknown, the last unfinished water change counts as recent during the first 30 min of uptime. With no level readings and an unreadable checkpoint or history, circulation stays off (`storage_unavailable`) until safe readings return, the records are readable again, or the first 30 min of uptime have passed. If `pump_hold` cannot be read or decoded at boot, the hold is assumed on.
* **Estimated litres:** `drained_l` and `refilled_l` (in the operation status and the Influx `aquarium_pump_operation` point) are estimates, not measurements: run time × the rated `flow_lph`. They appear only when the matching flow rate is set. A drain that kept running after the tank fell to the drain intake still counts that dry time, so `drained_l` then overstates the water actually removed; `refilled_l` likewise assumes the makeup pump delivered its rated flow the whole time.
* **Override duration:** a timed override set while the clock is synchronised lasts its `duration_s` of controller time, even if SNTP later steps the clock; the stored epoch expiry is used only after a restart.
* **Overrides need pump control:** `PUT /api/pumps/{id}/override` answers `503` (`pump control is not running`) while the pump loop does not run, because nothing would switch the relay: `components.pumps` is not `Running`, or NVS is unavailable. Clearing an override is always allowed. An override stored earlier still shows in the channel status until it is cleared or expires.
* **Return pump override:** while the return pump has an OFF override, the makeup pump is blocked (`return_off`) and top-offs and water changes do not start (`423`). A running refill pauses until the override ends. The 30 s restart lockout after a dry sump does not block the makeup pump, since only a refill can wet the sump again.
* **Water-change gap:** `min_water_change_gap_h` (0–168, default 12, 0 disables it) refuses a water change, scheduled or over the API, that would start sooner than this after the start of the previous water change that removed water (`423`, `blocked_by: recent_water_change` on a skipped window). A water change cancelled or interrupted before its drain pump ran does not count. Without a synchronised clock or a recorded start time the limit does not apply.
* **Incomplete refill:** a water change whose refill ended as `completed`, `sump_full` or `overflow` is recorded as `incomplete` (a failure) when the refill estimate stayed below 70 % of the drain estimate (both run time × `flow_lph`), or, with a flow unset, when the makeup pump never ran. A `completed` or `sump_full` refill is also `incomplete` when `sump_pump` still read dry (or faulty) as it ended. A drain that ran past the drain intake overstates `drained_l` and is graded `incomplete` too. Top-offs are not graded.
* **Follow-up refill:** a water change that drained and ended as `aborted`, `reservoir_empty`, `incomplete` or `refill_timeout` owes the rest of its refill (`refill_s` minus the refill that ran, or the whole `refill_s` when it all ran; at most 600 s). The debt is stored in NVS with the history and shown as `refill_pending`. Once the controller is idle with a synchronised clock, and the level readings have stayed healthy for 60 s with `sump_reserve` wet (and, when the floats are fitted, readable with neither the sump maximum nor the reservoir minimum tripped), it starts one top-off for that time, recorded with `follow_up: true`. It starts through the same checks as any top-off and ends on the refill-stop sensor like one. A full sump settles the debt without pumping. Any top-off that added water, a successful water change, a cancel and a flood alarm clear the debt; a follow-up that fails is not repeated. A suspended water change starts no follow-up until it is resumed or cancelled. The debt waits for these conditions without a time limit.
* **Top-off schedule:** scheduled top-offs are also what brings the sump back after a water change that did not refill it, since a top-off starts over a dry `sump_pump` and a tripped sump minimum float. Windows every 1–2 h of 120–300 s are cheap: the refill-stop sensor ends a window at once when the sump is full.
* **Starved circulation:** `circulation_starved` (in `/api/pumps`, in telemetry `pumps` and in the Influx `aquarium_pumps` point) turns on when, outside a running top-off or water change, `sump_pump` goes dry three times within 10 min or stays dry for 10 min, and turns off once it has stayed wet for 10 min. It reports only; it changes no output.
* **Float switches:** with `components.floats` running, a tripped float adds a blocker and never lifts one reported by the level sensors. The sump minimum stops the return pump, the UV lamp and the drain (`float_sump_min`) even without level readings, and releases them after 30 s back in the good state. A running drain under it counts no drain time and ends as `aborted` after 30 s, and a refill carries on. The sump maximum stops the makeup pump (`float_sump_max`) and ends a refill at once as `overflow`, graded as usual. The reservoir minimum stops the makeup pump (`float_reservoir_min`) and ends a refill as `reservoir_empty` after 30 s. A top-off may start over a tripped sump minimum, since only a refill can raise the sump; the sump maximum and the reservoir minimum refuse both operations (`423`). Unreadable floats drop their blockers, refuse a new water change (`floats_unavailable`) and let a top-off and a running operation carry on. A resumed operation is checked against the sump maximum, the reservoir minimum (refill only) and unreadable floats; a drain resumed under the sump minimum ends as `aborted` after 30 s instead of waiting, so the top-offs can refill the sump. All four floats tripped at once is reported as `power_suspect`: without 24 V every load is cut. A float that contradicts a healthy level sensor for 30 s (sump minimum over a wet `sump_pump`, reservoir minimum over a wet `sump_reserve`, sump maximum over a dry refill-stop sensor, reservoir maximum over a dry `reservoir_full`) puts that sensor on `floats.suspect_sensors`; 30 s of agreement removes it. The list changes no output.
* **Sensor plausibility:** `sump_return_level` wet over a dry `sump_pump`, `reservoir_full` wet over a dry `reservoir_ready`, and `reservoir_ready` wet over a dry `sump_reserve` contradict the mounting order, so both sensors of the pair are reported faulty and the pumps treat them as dangerous.
* **Boot:** the water-level sampler publishes nothing until every sensor has given `debounce_samples` agreeing readings (about 1 s), so the pump loop sees no levels at first and the return pump keeps running instead of reacting to the filters' starting value.
* **Restarts:** an operation interrupted by a restart resumes if the checkpoint is younger than `resume_window_s`, and is suspended otherwise. A wet or faulty tank overflow or sump flood sensor blocks both automatic and manual drain resumption. An operation resumes automatically at most once. After a second interruption it stays suspended until resumed over the API. While the checkpoint cannot be stored, both drain and makeup stay off (`storage_unavailable`); transfer continues once a checkpoint write succeeds, so a restart repeats at most one checkpoint interval of draining.
* **Cancellation:** the controller replaces the live checkpoint with a finished record that includes the drain history, then archives it. If storage cannot record the cancellation, the operation stops locally and repeated `DELETE` requests for it return `503` until cancellation is durable. A reboot can recover the 12-hour gap from the finished record even while the history key is unwritable.
* **Watchdog:** a separate `heartbeat` thread, with its stack in PSRAM, supervises every running loop. It reconfigures the ESP-IDF task watchdog to a 10 s timeout that panics and reboots, subscribes itself to it and, every 2 s, feeds it only while no supervised loop has been silent longer than its budget. Each loop beats through a queue. Every loop the firmware actually starts is registered when the thread starts and may stay silent for `startup_grace` (30 s) plus its budget before its first beat; one that never beats then stalls like any other. A loop that `components` does not start is never supervised. The budgets are:

  | Loop | Beats | Budget |
  |---|---|---|
  | `flood`, `heaters`, `co2`, `pumps`, `reservoir`, `levels`, `floats`, `debug` | every 1 s or faster | 2 s (`watchdog.fast_budget`) |
  | `telemetry` | every `sensors.read_interval` (2 s) plus the sampling time | 10 s (`watchdog.telemetry_budget`) |
  | `lighting` | every `lighting.update_interval` (30 s) | twice the interval |
  | `sump_light` | every `watchdog.sump_light_beat` (10 s), also without events | twice the beat |

  A stalled loop, the lighting loop included, or a blocked main task (all loops silent at once) stops the feeding, and the board reboots about 10 s later, leaving the relays to their fail-safe contacts. The name of the stalled loop is kept in RTC memory (`main` stands for the whole main task) and reported after the reboot. If the loop beats again before the timeout, the note is cleared and feeding resumes. The HTTP server, the InfluxDB export, WiFi, `health` and the NVS thread are not supervised. While supervision is unavailable, new top-offs and water changes are refused and the makeup pump stays off (`supervision_unavailable`), also in a running operation, so a water change that reaches its refill ends with `refill_timeout`. Supervision is also unavailable when the watchdog cannot be armed (the start continues, `watchdog.state` is `unavailable`).

  `system_health.watchdog` in telemetry and `/api/health` shows the state (`armed`, `stalled` or `unavailable`) and, per supervised loop, `silent_ms`, `max_silent_ms` (the longest silence since boot) and `budget_ms`. It is `null` in firmware without it. `system_health.last_reset` gives the `reason` for the last restart (`power_on`, `software`, `external`, `panic`, `task_watchdog`, `interrupt_watchdog`, `other_watchdog`, `brownout`, `deep_sleep` or `unknown`), `unexpected` (true for a panic, a watchdog or a brownout), `stalled_loop` and a random `boot_id` that changes on every start. A panic reset with a stall note is reported as `task_watchdog` with the loop; a `task_watchdog` without a loop means the `heartbeat` thread itself stopped. The chip's power glitch reset is reported as `brownout` and a CPU lockup as `panic`. The web and mobile dashboards show a supervision card with the number of supervised loops, the loop closest to its budget (above 75% the card turns degraded and the loop is flagged), and the last restart. While the watchdog is `stalled` the card names the loop that is over its budget (after a `main` stall the exact name comes from `last_reset.stalled_loop` after the reboot), and right after boot it shows `unavailable` until the first check (about 2 s). Pump and barrel supervision stays `unavailable` (the task watchdog is already fed) until every supervised loop has beaten once.

Cron schedules are evaluated in local time (`Settings.timezone`), and need an SNTP-synchronised clock to fire. SNTP starts only with WiFi (`components.wifi` not `Off`), so without WiFi the schedules never fire. A window fires at most once per local minute (date, hour and minute) within 24 h, so the repeated hour when daylight saving time ends, or SNTP stepping the clock back, does not fire it again. A restart within the minute in which a window already started its operation does not fire it again either. A clock step forward skips the windows in between without a `last_skipped` record.

> **Avoid pump windows between 02:00 and 02:59 local time.** With the default `CET-1CEST` zone that hour does not exist on the last Sunday of March, so a window there (for example `30 2 * * *` or `30 2 * * sun`) silently does not run that day, with no `last_skipped` record.

A snapshot covers `system_mode`, `system_health` (uptime, RSSI, free heap and `min_free_stack_kb`, the least free stack the main task has had since boot, exported to InfluxDB on `aquarium_health`; missing in snapshots from older firmware; `last_reset` and `watchdog` are described under the pump safeguards), `temperature` (tank and sump readings, `sensors_healthy`, and the optional `available` — false while `components.temperature` is not running, so the missing readings are not a fault; missing in snapshots from older firmware, where it counts as true), `heaters` (per heater: `active`, `mode` — `auto`, `manual_on` or `manual_off` — `fault` — `sensor_fault`, `probe_divergence`, `over_temperature`, `unavailable`, `output_error`, `low_water` (the sump heater under a tripped sump minimum float, and for 30 s after it, even under a manual `on`) or `null` — `override_expires_in_s` and `target_celsius`), `filtration`, `co2` (`solenoid_open`, `current_ph`, `ph_electrode_health`, `reason` — the rule keeping the valve closed, or `null` while it is open — `mode` — `auto`, `manual_on` or `manual_off` — `manual_lock`, `ph_latched`, `lockout_unsaved` — true while the lock or latch is not saved in NVS — `fault` — `output_error` or `null` — and `available` — false while the CO2 loop is not running; `reason`, `mode`, `manual_lock`, `ph_latched`, `lockout_unsaved`, `fault` and `available` are optional and missing in snapshots from firmware older than the CO2 loop; the former `drop_checker_ph_target` field is gone), `tds` (parts per million and conductivity), `ato`, `pumps` (per channel on/off state, `return_confirmed` — true only while the return pump is on and its last relay write succeeded — plus the running operation's kind and state, and `refill_pending`; InfluxDB records `refill_pending` on `aquarium_pumps` and `follow_up` on `aquarium_pump_operation`), `lighting` (`profile`, `channels` with `red_pct`/`green_pct`/`blue_pct`/`white_pct`, `override_active`, `available` — false while the lighting loop is not running), `sump_light` (`on`, `expires_in_s` — reported only while the light is on — `available`), `water_level` (wet/faulty flags for `sump_mechanical`, `sump_biological`, `sump_pump`, `main_tank`, `sump_reserve`, `sump_return_level`, `reservoir_ready` and `reservoir_full`, plus `sensors_healthy`, exported to InfluxDB as `aquarium_water_level,sensor=<name>`, and the optional `expander` — `state` (`ready`, `unreachable` or `rejected`, the last for a chip that answers but does not keep its configuration) and `restores`, the configurations restored after a chip reset since boot; reported even while the levels are unavailable, missing while `water_level` is `Off`, held at the result of the single boot attempt while it is `Initialized` and in snapshots from older firmware; InfluxDB records it as `expander_ready` and `expander_restores` on `aquarium_health`), `floats` (missing while `components.floats` is not initialised: `available`, `sump_min`, `sump_max`, `reservoir_min` and `reservoir_max` — `ok`, `tripped` or `null` while unreadable — `power_suspect`, `suspect_sensors` and the optional `expander`; InfluxDB records it as `aquarium_floats`), `leak_detected` (at least one current floor alarm) and `run_mode` (`normal` or `debug`; the apps show the Debug screen and banner when it is `debug`). The `flood` section adds `probes.reservoir`, `probes.sump` and the persistent `latched` lockout. Before sampling, `probes` is null. Clearing a restored lockout requires running flood monitoring and a dry reading from both probes. InfluxDB records these as `flood_reservoir`, `flood_sump` and `flood_latched` on `aquarium_health`. Raw probe voltages are deliberately **not** part of the snapshot — they are diagnostics for the calibration screen, served by `/api/probe`, and are not exported to InfluxDB. InfluxDB records lighting as `aquarium_lighting` with `profile`, `red_pct`, `green_pct`, `blue_pct`, `white_pct` and `override` only while the lighting loop has published (`lighting.available`), and `sump_light` only while the sump light control is available; with neither, no `aquarium_lighting` line is written. InfluxDB records CO2 as `aquarium_co2` with `ph` and `electrode_health`, plus the booleans `solenoid_open`, `manual_lock`, `ph_latched` and `fault` (true while the valve reports an output error) only while the CO2 loop runs (`co2.available`); the `ph_target` field is no longer written. The web and mobile apps accept a `co2` block without the new fields: they show CO2 as not running and never call `/api/co2`, while the rest of the dashboard keeps working. The CO2 card takes the valve state, the reason, the mode, the manual lock, the latch flag and the output fault from the live SSE snapshot; `GET /api/co2` only adds the details (the pH and time of the latch, today's window, the remaining override time), so a failed refresh never leaves a stale valve state on screen. Every `expires_in_s` value (lighting override, heaters, sump light, CO2 override) rounds up to whole seconds.

The same contract is available to TypeScript clients as `packages/api-client`,
generated from these Rust types — see [The HTTP contract](#the-http-contract).

### Full drain and full fill

Two API-only operations take the whole system down and bring it back. They have no schedule.

```bash
device POST /api/full-drain '{"confirm":"drain_all"}'
device POST /api/full-fill '{"confirm":"fill_all"}'
```

(`device` is the helper from the [HTTP API](#http-api) examples.)

> **A full drain must be attended.** The drain pump sits in the sump and the tank does not drain into it by itself: you run a hose from the tank to the sump. The controller cannot stop that hose. Whenever the drain is over or interrupted (it ends, is cancelled or aborted, a flood alarm, a power cut) pull the hose out, or the tank empties into the sump and over its rim. Leave it in during the normal pauses, and keep its flow below the drain pump's but high enough that the pauses stay under 4 h in total.

* **Settings:** `system_volume_l` (1–10000 L or `null`, the whole system) is needed by both. A drain also needs `flow_lph.drain`; a fill needs `reservoir_ready_l` and `flow_lph.makeup`. Without them the start is refused (`400`).
* **Draining:** the return pump and the UV lamp stay off. After the sump has read dry (or the sump minimum float tripped) for 30 s the drain pump stops and waits. It starts again once the sensor has stayed wet for 2 min, or at once on a wet sump flood sensor or a tripped sump maximum float. A sump that stays dry for 15 min ends the drain as `emptied`.
* **Drain limits:** more than 1.5 × `system_volume_l` / `flow_lph.drain` of drain-pump time, or 4 h of waiting in total, ends as `drain_timeout`.
* **Drained state:** set when a full drain **starts** and kept in NVS (`pump_drain`; an unreadable record counts as drained). While it is set the heaters are off (`system_drained`), the CO2 valve is closed, pH reads `unavailable`, pH and TDS calibration is refused (`423`), the return pump and the UV lamp are off, and top-offs and water changes are refused. Debug mode and manual overrides do not lift it. The pump relays are held off from boot. It is cleared by a completed full fill, or by `DELETE /api/full-drain/state` after a refill by hand.
* **Hardware limit:** the return pump and the UV lamp sit on NC contacts, so they are energised while the ESP32 is unpowered or has not booted yet. Only the sump minimum float cuts them then.
* **Filling:** starts from the drained state, or with `"force": true` while the sump is low, which sets the drained state. Each batch pumps the barrel into the sump while the return pump moves the water up. When the barrel runs empty, the makeup pump stops and the barrel controller is allowed to refill it to `target_tds_ppm`, whatever `auto_fill` says.
* **Fill ending:** a wet main tank sensor (`overflow`) or the refill-stop sensor after the makeup pump ran (`sump_full`) ends it as a success and clears the drained state. If by then the makeup pump has delivered less than half of `system_volume_l` (run time × `flow_lph.makeup`), for example with a dead return pump, it ends as `incomplete` and the system stays drained: check the tank, and if it really is full use `DELETE /api/full-drain/state`. A fill restarted after a failure can end this way too.
* **Fill limits:** at most `ceil(system_volume_l / reservoir_ready_l) + 2` batches, a time limit per batch and 4 h for one barrel refill. Running out ends as `refill_timeout`. Lost level readings, a lost TDS probe, a failed barrel fill or an unavailable watchdog end it as `aborted`. A failed or cancelled fill leaves the system drained.
* **Barrel hold:** during a water change, a top-off or a full drain the barrel controller opens no inlet (a full drain also stops the mixer). A barrel fill it interrupts is not counted as a fault.
* **Status:** `/api/pumps` reports `system_drained`, `operation.phase`, `operation.batch`, `operation.planned_batches`, `last_full_drain` and `last_full_fill`. A blocked start or resume answers `423` with `{"blocked_by":...,"reason":...}`. `DELETE` cancels; `POST /api/full-drain/resume` and `/api/full-fill/resume` continue an operation suspended by a restart.

### CO2 control

The CO2 loop opens the solenoid for a daily window tied to the lighting schedule and closes it whenever a safety rule blocks it. It re-evaluates on every telemetry snapshot, every pH sample, every API change, when an override expires, when the snapshot or the pH reading goes stale, and at least once a second (`co2.stale_check`). It drives the relay only when its decision changes or the previous write failed, and the first pass after boot always sets it.

* **Window:** the valve opens `open_before_sunrise_min` before the sunrise and closes `close_before_sunset_min` before the sunset of the lighting schedule for the current month (`LightingSchedule::solar_bounds`). Both default to 60 min (range 0–180). The window is half-open: open from `opens_at` up to, but not including, `closes_at`. With the defaults it runs 03:30–19:50 in June and 06:35–15:00 in December. `window` in the status shows today's window in minutes of the local day.
* **Rules**, checked in this order; the first that applies decides, and when it closes the valve its name is the `reason`. Rules 1–11 are the blockers: an `on` override never gets past them.
  1. `manual_lock` — the manual lock is on
  2. `ph_low` — the pH latch has tripped
  3. `leak` — a floor alarm, current or latched
  4. `snapshot_stale` — no telemetry snapshot received within `co2.snapshot_stale` (10 s)
  5. `flood_unavailable` — telemetry carries no flood probe reading (`flood.probes` is `null`), so a dry floor cannot be confirmed
  6. `ph_unavailable` — no plausible pH measurement younger than `co2.ph_stale` (10 s); a republished snapshot carrying an old reading does not count, and a failed read or a value that is not finite or lies outside 0–14 counts as no measurement
  7. `pumps_unsupervised` — `pumps.supervision` in telemetry is not `active`, so the reported pump states cannot be trusted
  8. `return_off` — the return pump is off, or its last relay write failed (`pumps.return_confirmed` is false), the same confirmation the UV lamp needs before it starts
  9. `tank_overflow` — the `main_tank` sensor is wet or faulty; missing level data does not block CO2
  10. `circulation_starved` — the pumps report starved circulation
  11. `water_moving` — a top-off or water change in any phase, including `suspended` and `resuming`, or the drain or makeup pump running
  12. `manual_off` — an `off` override is running
  13. an `on` override is running: the valve opens (`reason` is `null`)
  14. `time_unavailable` — no synchronised local time, or a clock reporting a month outside 1–12
  15. the current minute is inside today's window: the valve opens (`reason` is `null`)
  16. `outside_window` — outside today's window
* **pH latch:** pH below `ph_floor` (default 6.4, range 5.5–7.5) for `ph_trip_s` (default 60 s, range 10–600) trips the latch. The count starts with the first reading below the floor and restarts only on a reading at or above `ph_floor` + 0.05. A reading in between, or a single failed read, neither starts nor restarts it, so electrode noise around the floor does not hold the latch off. While pH is unavailable (rule 6) the count pauses at the moment the last reading expired, even when the loop notices it later: the valve is closed, the time does not count, and the count resumes from where it stopped with the next reading below the floor, so a probe that keeps dropping out cannot put the latch off forever. Reaching the trip time exactly when a reading expires latches its last valid pH, even if the loop next sees a healthy reading. The latch is written to NVS with the pH and the epoch second it tripped (`null` before SNTP) and survives a reboot. If the write fails, the latch holds in RAM, the error is logged and the loop retries the write on every pass. Clear it with `DELETE /api/co2/ph-latch` once a fresh reading is back at or above `ph_floor`. While pH is still below the floor the request is a `409` with `ph_low`, and without a fresh reading a `409` with `ph_unavailable`. Clearing the latch restarts the count.
* **Manual lock:** `PUT /api/co2/lock` with `{"locked":true}` keeps CO2 closed until `{"locked":false}`, across reboots. The lock is stored in NVS, and a change that cannot be written is a `500`. A lock takes effect at once even then: it holds in RAM, closes the valve and the loop retries the write on every pass. An unlock takes effect only once it is stored, so a failed unlock leaves the lock on. Lifting the lock is always allowed. The dashboards warn when either active lockout may be lost on restart (`lockout_unsaved: true`). Earlier CO2 firmware omits this field in telemetry and status responses. Both apps accept those responses and show that persistence is unknown.
* **Override:** `PUT /api/co2/override` with `{"state":"on","duration_s":…}` or `{"state":"off","duration_s":…}` forces the valve for 1–14 400 s (4 h). `duration_s` is required; `0`, a missing value or more than 14 400 s is a `400` and is never clipped. `on` while a blocker applies is a `409` whose body names the blocker (for example `return_off`), and nothing changes. A blocker that appears during an `on` override closes the valve; the override keeps running until it expires or is cleared, and the valve reopens if the blocker goes away first. Overrides live in RAM and end with a reboot. `DELETE /api/co2/override` returns to the daily cycle (`204`).
* **Freshness:** an `on` override and a latch clear are judged when the request arrives, not at the loop's last pass: a snapshot or pH reading that has gone stale by then counts as missing, so a stalled loop cannot clear a latch or open the valve on old data.
* **Output errors:** a GPIO write the driver refuses is reported as `fault: output_error`. A failed open is followed at once by a close attempt, and the status shows the valve closed. A failed close leaves the status showing the valve as possibly open, and the loop retries the close on every pass. The next successful write clears the fault.
* **Boot and NVS:** the settings and the lockout (manual lock and pH latch) are two NVS records, `co2_settings` and `co2_lockout`. A pH latch or manual lock restored from NVS keeps the valve closed from the first pass. A first boot with neither record starts with `co2.defaults` and no lock. Every other outcome ends in a manual lock, and the error is logged:
  * the lockout record cannot be read, does not decode or carries a latch pH outside 0–14: CO2 starts with the manual lock on. A record that could not be read is read again before the next lockout write (a lock change, a tripped or cleared latch), and a latch stored in it is kept, so an unlock never erases a latch it has not seen; while the record still cannot be read, that write is refused (`500`) and the lock stays on. The next write replaces a record whose size exceeds 512 bytes or whose contents fail to decode
  * the settings record cannot be read, does not decode or fails validation: the firmware starts on `co2.defaults` with a forced manual lock, so dosing never resumes on its own with a default pH floor. A pH latch that was read is kept. The forced lock lives in RAM until the next lockout write (a tripped latch, a lock change, a cleared latch) stores it; lift it with `PUT /api/co2/lock` once the settings are checked. While the record still cannot be read, `PATCH /api/co2/settings` reads it again first and is refused (`500`) until that read succeeds; the change then applies on top of the stored settings. A record that fails to decode or validate is replaced by the next change, applied on top of `co2.defaults`
  * the NVS partition is unusable or its namespace cannot be opened: both records count as unreadable, and because nothing can be written the lock cannot be lifted (`500`) until NVS works again — see [Firmware settings](#firmware-settings)
* **Other components:** with `components.flood` not `Running` there is no flood probe reading, so the valve stays closed with `flood_unavailable`. With `components.ph` not running there is never a pH reading, so the valve stays closed with `ph_unavailable`. With `components.pumps` in `Off` or `Initialized`, `pumps.supervision` is not `active`, so the valve stays closed with `pumps_unsupervised`; the reported `return` state plays no part, because without a running pump loop it reads as on. The same holds after boot until the watchdog is armed, and while any supervised loop is stalled. The CO2 loop's heartbeat joins the loop watchdog described under the pump safeguards: a stalled loop resets the board, the relay releases and the firmware closes the valve again as its first step.
* **Not running:** with `components.co2` not `Running`, or without running telemetry, the loop does not start: the firmware only holds the valve closed and telemetry reports `co2.available: false`. `/api/co2*` keeps working on the state in NVS. Settings and the manual lock are stored, and an `off` override is accepted without effect. An `on` override is a `409` naming the first blocker (`snapshot_stale` unless a lock or latch is set), and clearing a tripped latch is a `409` with `ph_unavailable`.

Every `200` from `/api/co2`, `/api/co2/override`, `/api/co2/lock` and `/api/co2/ph-latch` returns the full status:

```json
{
  "open": false,
  "reason": "ph_low",
  "mode": "auto",
  "override_expires_in_s": null,
  "manual_lock": false,
  "ph_latch": { "tripped_at_epoch_s": 1796380000, "ph": 6.31 },
  "lockout_unsaved": false,
  "window": { "opens_at_min": 330, "closes_at_min": 915 },
  "fault": null
}
```

`mode` is `auto`, `manual_on` or `manual_off`; `window` is `null` without local time; `fault` is `output_error` or `null`; `lockout_unsaved` is `true` while the lock and latch shown are not the ones known to be in NVS (a write that failed and is being retried, a lock forced at boot, or a record that could not be read); `override_expires_in_s` rounds up to whole seconds. Until the loop has made its first pass, and while it is not running, `open` is `false`, `reason` is the current blocker and `window` is `null`.

### Barrel fill operation

* `auto_fill` defaults to false. Once enabled, it starts a fill after the full sensor has been continuously dry for `refill_debounce_s` (default 10 min). Wet, faulty or unavailable readings reset the timer.
* With a target TDS, RO primes an empty barrel until the mixer is submerged. After mixing, a fresh TDS reading below target selects a tap pulse. At or above target the controller selects RO. At full level it stops the inlets and checks the mixed water against the tolerance.
* With `components.floats` running, a tripped reservoir minimum float counts as an empty barrel (the mixer stops, a fill may run) and a tripped reservoir maximum float as a full one.
* During a water change both inlets and the booster stop. The mixer can keep running and the fill can continue afterwards. Each inlet defaults to 90 min of cumulative use followed by at least 15 min of rest.
* Measure `empty_fill_s` with RO alone. If combined valve-open time exceeds 120% of that value while the full sensor is dry, all outputs stop and NVS retains an `overtime` fault. A detected leak also locks all outputs. Inspect the cause before clearing a fault.
* An interrupted fill sets `held_after_reboot` until an accepted manual fill. An automatic fill ending in `timeout`, `blocked`, `tds_unavailable` or `aborted` sets `auto_latched`, which survives restarts. A faulty full sensor during a fill closes the inlets and ends the fill as `blocked`. An accepted manual fill or a healthy wet full sensor clears that latch.

Refusals and status codes for each barrel request are in the OpenAPI document (`/docs` in the web app).

## Project Structure

```text
├── crates/
│   ├── core/                    # aquarium-core — hardware-free, host-testable
│   │   ├── src/
│   │   │   ├── domain/          # lighting, sump_light, water, heater, pump, reservoir, flood, cron, metrics, calibration
│   │   │   ├── protocol/        # ds18b20, xkc_y25, ads1115, ph, tds, influx line protocol, settings_record
│   │   │   ├── ports/           # inbound (telemetry, lighting, calibration, probe, heater, pump, reservoir, sump_light) / outbound
│   │   │   ├── application/     # collector, water_level sampler, calibration, heater, pump, reservoir, lighting loop, sump_light, metrics_export
│   │   │   ├── adapters/
│   │   │   │   ├── inbound/http/  # picoserve router, AQ1 auth layer, nonce cache, device clock, SSE, handlers
│   │   │   │   └── outbound/    # in-memory stores
│   │   │   └── secret.rs        # redacting Secret<T> newtype
│   │   └── tests/               # http_* route tests, e2e_* scenario tests on the simulator
│   ├── request-signing/         # AQ1 signing, response sealing and test vectors, shared by core and iron-vox
│   ├── iron-vox/                # notification service: telemetry observer, settings API, delivery workers
│   │   ├── migrations/          # PostgreSQL preferences and push subscriptions
│   │   └── src/                 # domain, ports, adapters, startup, settings
│   └── firmware/                # aquarium-controller — ESP32-S3 firmware
│       ├── .cargo/config.toml   # xtensa target, linker, ESP-IDF env
│       ├── src/
│       │   ├── adapters/outbound/  # i2c/ (shared bus, ads1115, mcp23017), ds18b20, xkc_y25, ssr, relay, flood, pwm, lighting, sump_light, nvs_lighting, influx, nvs_*
│       │   ├── infrastructure/  # wifi, clock (SNTP), system_health
│       │   ├── startup/         # task graph: sensors, lighting, control loops, network, monitoring
│       │   ├── board.rs         # peripheral and pin assignment
│       │   ├── diagnostics.rs   # ROM discovery, ADC, SSR and relay probe modes
│       │   ├── settings.rs      # compile-time configuration
│       │   └── main.rs          # entry point, run-mode dispatch
│       ├── partitions.csv       # 8 MiB layout (5 MiB factory app + SPIFFS)
│       └── sdkconfig.defaults   # CPU/PSRAM/stack/socket tuning
├── packages/
│   ├── api-client/              # typed HTTP + SSE client with request signing, generated from the Rust DTOs
│   │   ├── src/generated/       # ts-rs output — not committed, run `make types`
│   │   └── openapi.json         # OpenAPI 3.1 document — committed, run `make openapi`
│   ├── view-model/              # client-side view models shared by the apps
│   ├── i18n/                    # translations
│   └── theme/                   # design tokens
├── apps/
│   ├── mobile/                  # Expo client (expo-router, TanStack Query, react-hook-form)
│   │   └── src/
│   │       ├── app/             # routes only, one screen each
│   │       ├── components/      # atoms / molecules / organisms / pages / utility
│   │       └── device/          # config schema, secure storage, fetch seam, SSE hook
│   └── web/                     # web client, served by Caddy (see docker/README.md)
├── scripts/                     # device-request.mts: signed requests from the shell; k8s-*.sh: cluster tokens and smoke test
├── docker/                      # compose stack: InfluxDB, Caddy (the aquarium-web image), Iron Vox, PostgreSQL, Redis, Iron Guard
├── deploy/                      # Kustomize base for Kubernetes and the k3d test overlay (see deploy/README.md)
├── Makefile                     # build, flash, monitor, test, lint, size, smoke, types
└── package.json                 # yarn 4 workspace root
```

## Development and Testing

The core crate is built for the host, so tests run without hardware. The xtensa
target lives in `crates/firmware/.cargo/config.toml` rather than at the root, so
host commands need no `--target` override:

* **Run tests:** `make test` (or `make test-watch` with `cargo-watch`)
* **Run clippy:** `make lint` — core on the host target, firmware on `xtensa-esp32s3-espidf`, both `-D warnings`
* **Check formatting:** `make fmt-check` (`make fmt` to apply)
* **JavaScript:** `make js-lint`, `make js-test`
* **Everything CI gates on:** `make ci`

Firmware commands run from `crates/firmware`, which the Makefile handles — run
`make`, not bare `cargo`, or the ESP-IDF environment will not be picked up.

### The HTTP contract

`packages/api-client/src/generated/` is produced from the serializable types in
`crates/core/src/domain/` by `ts-rs`, and is **not** committed — the Rust types
are the only source of truth. After changing a DTO:

```bash
make types         # regenerate
make types-check   # regenerate, then type-check the client against it
```

A fresh checkout has to run `make types` once before the mobile client will
type-check or bundle.

The OpenAPI document `packages/api-client/openapi.json` is generated from the
same types plus the route descriptions in
`crates/core/src/adapters/inbound/http/openapi/`, and **is** committed, so an
API change shows up in the pull request diff. Tests check it in both
directions: every documented operation reaches a route of the real router, and
every `GET` response validates against its documented schema
(`crates/core/tests/openapi_*.rs`); `packages/api-client/src/openapi.test.ts`
checks that every call the client makes is documented. A route that exists in
the router but in neither the document nor the client goes unnoticed, because
picoserve does not expose its route list.

```bash
make openapi        # regenerate after changing a route or a DTO
make openapi-check  # what CI runs
```

### Mobile client

```bash
make app-install
make types
make app-start     # Expo dev server
```

Enter the controller's host and port in the settings screen, plus the `API_TOKEN`
from `.env` (or the `API_READ_TOKEN` for a view-only phone) and, to change notification
settings, the `IRON_VOX_TOKEN` ("Iron Vox token"). The screen probes `GET /api/health` before saving, so a wrong
address or key fails at entry. The tokens are kept in `expo-secure-store`. The
telemetry screen subscribes to `/api/events` over `expo/fetch`, which is the one
`fetch` on React Native that can stream a response body.

Device discovery is out of scope: the firmware does not advertise mDNS, so the
address is entered by hand.

#### Component architecture

Atomic Design, mirroring the conventions of the portfolio design system — each
component is a PascalCase directory holding `types.ts`, `styles.ts` and the
component:

```text
src/app/                  # route files only, each mounting one page
src/components/
├── atoms/                # Button, Input, Card, Alert, Badge, Spinner, TextDisplay
├── molecules/            # FormField, MetricList, ScreenMessage
├── organisms/            # DeviceForm, TelemetryPanel
├── pages/                # TelemetryPage, DeviceSettingsPage
└── utility/              # theme, providers, formatters
src/device/               # form schema, secure storage, fetch seam, SSE hook
```

`components/utility/theme.ts` is the Tokyo Night palette from the portfolio's
`styles/palette.scss`, ported to TypeScript: `rem` spacing resolved to px, Sass
colour functions evaluated to literals, and shadows expressed as React Native
`boxShadow` arrays. Gradient button variants use `expo-linear-gradient`.

The portfolio's components themselves are not reusable here — they are DOM
components using `className` and imported `.scss`, which React Native has no
equivalent for. The atoms are reimplemented on RN primitives with the same prop
vocabulary, so `Button`, `Card`, `Input` and friends take the same variants and
sizes as on the web.

### Continuous integration

Pull requests run `ci.yml`. It looks at the changed paths and calls the reusable workflows that cover them; a newer push to the same pull request cancels the run in progress. Its `CI result` job passes when every called workflow passed or was not needed.

`main` takes changes only through pull requests, merged with a merge commit once `CI result` has passed on a branch that is up to date with `main`, so the merge is exactly what was tested and nothing reruns after it. Force pushes to `main` and deleting it are blocked, and merged branches are deleted.

* `rust_ci.yml` (Rust changes) — formatting, clippy (core and Iron Vox on host, firmware on xtensa), host tests, Iron Vox tests against Redis and PostgreSQL, an Iron Vox image build that runs `iron-vox --version`, contract generation, clippy with the openapi feature, the OpenAPI freshness check (make openapi-check), and a release firmware build, via `esp-rs/xtensa-toolchain`.
* `js_ci.yml` (web, packages or the contract) — installs stable Rust only to run `make types`, then lints, type-checks and tests the yarn workspaces.
* `k8s.yml` (anything that ends up in the images or `deploy/`) — validates `deploy/` with kubeconform, then builds the three images and runs `scripts/k8s-smoke.sh` on a k3d cluster: every workload must roll out, every route behind Caddy must answer, and the network policies must block what they should.

`rust_ci.yml`, `js_ci.yml` and `k8s.yml` can also be run by hand from the Actions tab. Outside the pull request gate:

* `release.yml` — when a merge into `main` changes the version `deploy/base` pins: builds the web client, builds the `iron-vox`, `iron-guard` and `aquarium-web` images, runs each once, pushes them to GHCR and creates the GitHub release with its tag on the merge commit. Run by hand it builds and runs the images without publishing.
* `soak.yml` — every night at 03:00 and on demand: the month-long simulated-aquarium soak (`make test-soak`).

### Releases

A release is a merged pull request that pins `deploy/base` to a new `vX.Y.Z`. `make release VERSION=X.Y.Z` opens it: it branches `release/vX.Y.Z` off `origin/main` in a temporary worktree, so the current checkout is left alone, pins the three images in `deploy/base/kustomization.yaml`, pushes the branch and opens the pull request with `gh`. Merging it publishes the images and creates the `vX.Y.Z` release:

* `ghcr.io/robertmon-dev/iron-vox:vX.Y.Z` (the API and, with the `worker` argument, the delivery worker)
* `ghcr.io/robertmon-dev/iron-guard:vX.Y.Z`
* `ghcr.io/robertmon-dev/aquarium-web:vX.Y.Z` (Caddy with the built web client and `docker/caddy/Caddyfile`)

Only `linux/amd64` is built, and there is no `latest` tag. GHCR creates each package as private on its first push: after the first release, open every package's settings on GitHub once and set its visibility to public, so clusters can pull without credentials.

The images carry no environment-specific values. The web client gets the Influx org and bucket at runtime from `/runtime-config.js`, which Caddy renders from `INFLUX_ORG` and `INFLUX_BUCKET`.

### Kubernetes

`deploy/base` runs the same stack as compose on Kubernetes, in two namespaces: the databases in `aquarium-data`, the services in `aquarium`. Every pod has its CPU and memory reserved (Guaranteed QoS), the databases outrank the services, each namespace has a quota, and network policies deny everything except the connections the stack needs. The base creates no Secrets and no Ingress; an overlay adds those and the environment's settings. [`deploy/README.md`](deploy/README.md) lists what an overlay has to provide.

* `make k8s-check` — render and validate the manifests (part of `make ci`)
* `make k8s-test` — the smoke test on a throwaway k3d cluster (builds three images; run it alone)
* `make k8s-influx-tokens` — print the `influx-scoped-tokens` Secret for the current cluster
* `make release VERSION=X.Y.Z` — open the pull request that releases `vX.Y.Z`

The kube tools (`kubectl`, `kustomize`, `kubeconform`, `k3d`, `jq`) and `gh` come with the flake's dev shell.

## Support

The firmware logs through `tracing` to the serial console (`make monitor`). With the `health` component set to `Running`, it reports stack high-water mark, free internal heap and the minimum free heap every 30 seconds, and raises an error-level log once stack headroom drops below 16 KiB. `CONFIG_FREERTOS_WATCHPOINT_END_OF_STACK` is enabled on purpose — it turns a stack overrun into an immediate, legible abort instead of corruption elsewhere.

For a flashed board on the network, `make smoke IP=...` exercises authentication, telemetry, the SSE stream and the full lighting-override lifecycle and the sump light in one run.

### Known issues

* **Firefox exhausts the HTTP slots.** The controller serves at most four connections at once (`http.max_connections`) and closes any further one at once (`connection rejected: all slots busy`). Firefox opens spare connections ahead of time and holds them idle, which can fill every slot next to the event stream and the polling of the Debug screen. Requests then fail with `NetworkError when attempting to fetch resource` and the Debug screen reports `the device refused that`. Other browsers are not affected. Raising the slot count is not an option: the internal heap runs low already.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT), at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this project by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
