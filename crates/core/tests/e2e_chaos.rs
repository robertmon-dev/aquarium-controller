#![recursion_limit = "256"]

mod common;
mod sim;

use std::collections::BTreeMap;
use std::time::Duration;

use tokio::task::LocalSet;

use aquarium_core::domain::floats::FloatRole;
use aquarium_core::domain::pump::{
    OperationKind, OperationState, PumpId, PumpSettingsPatch, PumpsStatus, WaterChangePlan,
};
use aquarium_core::domain::water::{WaterLevelRole, WaterLevelState};
use aquarium_core::ports::inbound::PumpControl;
use aquarium_core::ports::outbound::PumpRecord;

use sim::{
    Aquarium, Fault, FloatFault, FloatRig, Layout, Lcg, Options, Sensors, Sim, FIRMWARE_FILTER,
};

const STEP_S: f64 = 0.1;
const WARMUP_S: f64 = 30.0;
const CHAOS_UNTIL_S: f64 = 600.0;
const HEAL_AT_S: f64 = 900.0;
const OPERATOR_AT_S: f64 = 960.0;
const END_AT_S: f64 = 960.0 + 2700.0;
const CALM_S: f64 = 120.0;
const RESERVOIR_L: f64 = 150.0;
const SETTINGS: &str =
    r#"{"flow_lph":{"makeup":600,"drain":1500},"refill_stop_sensor":"sump_return_level"}"#;
const PLAN: WaterChangePlan = WaterChangePlan {
    drain_s: 112,
    settle_s: 30,
    refill_s: 600,
};

#[derive(Debug, Clone, Copy)]
enum Action {
    Sensor(WaterLevelRole, Option<Fault>),
    Outage(bool),
    RefuseOff(Option<PumpId>),
    RefuseWrites(bool),
    Down { power: bool },
    Up { synced: bool },
    Damage(PumpRecord),
    Float(FloatRole, Option<FloatFault>),
    FloatsDead(bool),
    FloatPower(bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Stuck,
    Flap,
    Unplug,
    Short,
    Outage,
    Relay,
    Storage,
    Restart,
    Damage,
    Float,
}

struct Episode {
    kind: Kind,
    from_s: f64,
    to_s: f64,
    note: String,
}

struct Plan {
    actions: Vec<(f64, Action)>,
    episodes: Vec<Episode>,
    operation: Option<OperationKind>,
}

fn small_drain() -> bool {
    std::env::var("CHAOS_SMALL_DRAIN").is_ok_and(|value| value == "1")
}

fn plan_for_run() -> WaterChangePlan {
    if small_drain() {
        WaterChangePlan {
            drain_s: 60,
            ..PLAN
        }
    } else {
        PLAN
    }
}

fn settings() -> PumpSettingsPatch {
    let mut patch: PumpSettingsPatch = serde_json::from_str(SETTINGS).expect("json");
    if small_drain() {
        patch.sump_buffer_l = Some(Some(30));
    }
    patch
}

fn pick<T: Copy>(rng: &mut Lcg, from: &[T]) -> T {
    from[rng.next_u32() as usize % from.len()]
}

fn shuffled(rng: &mut Lcg, roles: &[WaterLevelRole]) -> Vec<WaterLevelRole> {
    let mut roles = roles.to_vec();
    for i in (1..roles.len()).rev() {
        roles.swap(i, rng.next_u32() as usize % (i + 1));
    }
    roles
}

fn plan(seed: u64) -> Plan {
    let mut rng = Lcg::new(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x5EED);
    for _ in 0..8 {
        rng.next_u32();
    }
    let operation = match rng.next_u32() % 10 {
        0..=5 => Some(OperationKind::WaterChange),
        6..=7 => Some(OperationKind::TopOff),
        _ => None,
    };
    let mut actions = Vec::new();
    let mut episodes = Vec::new();
    let count = 1 + rng.next_u32() % 3;

    for _ in 0..count {
        let kind = pick(
            &mut rng,
            &[
                Kind::Stuck,
                Kind::Flap,
                Kind::Unplug,
                Kind::Unplug,
                Kind::Short,
                Kind::Outage,
                Kind::Relay,
                Kind::Storage,
                Kind::Restart,
                Kind::Restart,
                Kind::Damage,
                Kind::Float,
            ],
        );
        let from = rng.range(WARMUP_S + 1.0, CHAOS_UNTIL_S);
        let long = rng.coin();
        let length = if long {
            rng.range(20.0, 280.0)
        } else {
            rng.range(0.5, 20.0)
        };
        let to = from + length;
        let note = match kind {
            Kind::Stuck => {
                let role = pick(&mut rng, &WaterLevelRole::ALL);
                let fault = pick(&mut rng, &[Fault::StuckWet, Fault::StuckDry]);
                actions.push((from, Action::Sensor(role, Some(fault))));
                actions.push((to, Action::Sensor(role, None)));
                format!("{role:?} {fault:?}")
            }
            Kind::Flap => {
                let role = pick(&mut rng, &WaterLevelRole::ALL);
                actions.push((from, Action::Sensor(role, Some(Fault::Flapping))));
                actions.push((to, Action::Sensor(role, None)));
                format!("{role:?}")
            }
            Kind::Unplug | Kind::Short => {
                let (roles, fault): (Vec<_>, _) = if kind == Kind::Unplug {
                    (WaterLevelRole::ALL.to_vec(), Fault::StuckDry)
                } else {
                    (
                        vec![
                            WaterLevelRole::MainTank,
                            WaterLevelRole::SumpMechanical,
                            WaterLevelRole::SumpBiological,
                        ],
                        Fault::StuckWet,
                    )
                };
                let skew = if rng.coin() { 0.0 } else { 0.35 };
                let order = shuffled(&mut rng, &roles);
                let mut at = from;
                for &role in &order {
                    actions.push((at, Action::Sensor(role, Some(fault))));
                    at += rng.range(0.0, skew);
                }
                let mut at = to.max(at + 0.2);
                for role in shuffled(&mut rng, &roles) {
                    actions.push((at, Action::Sensor(role, None)));
                    at += rng.range(0.0, skew);
                }
                format!("skew {skew} first {:?}", order[0])
            }
            Kind::Outage => {
                actions.push((from, Action::Outage(true)));
                actions.push((to, Action::Outage(false)));
                String::new()
            }
            Kind::Relay => {
                let id = pick(&mut rng, &PumpId::ALL);
                actions.push((from, Action::RefuseOff(Some(id))));
                actions.push((to, Action::RefuseOff(None)));
                format!("{id:?} refuses off")
            }
            Kind::Storage => {
                actions.push((from, Action::RefuseWrites(true)));
                actions.push((to, Action::RefuseWrites(false)));
                "writes refused".to_string()
            }
            Kind::Restart => {
                let power = rng.coin();
                let synced = rng.chance(0.7);
                actions.push((from, Action::Down { power }));
                actions.push((to, Action::Up { synced }));
                format!("power {power} synced {synced}")
            }
            Kind::Damage => {
                let record = pick(
                    &mut rng,
                    &[
                        PumpRecord::Checkpoint,
                        PumpRecord::LastOperations,
                        PumpRecord::ReturnHold,
                    ],
                );
                actions.push((from, Action::Down { power: false }));
                actions.push((from, Action::Damage(record)));
                actions.push((to, Action::Up { synced: true }));
                format!("{record:?}")
            }
            Kind::Float => match rng.next_u32() % 3 {
                0 => {
                    let role = pick(&mut rng, &FloatRole::ALL);
                    let fault = pick(&mut rng, &[FloatFault::StuckOk, FloatFault::StuckTripped]);
                    actions.push((from, Action::Float(role, Some(fault))));
                    actions.push((to, Action::Float(role, None)));
                    format!("{role:?} {fault:?}")
                }
                1 => {
                    actions.push((from, Action::FloatsDead(true)));
                    actions.push((to, Action::FloatsDead(false)));
                    "expander dead".to_string()
                }
                _ => {
                    actions.push((from, Action::FloatPower(true)));
                    actions.push((to, Action::FloatPower(false)));
                    "supply lost".to_string()
                }
            },
        };
        episodes.push(Episode {
            kind,
            from_s: from,
            to_s: to,
            note,
        });
    }

    actions.sort_by(|a, b| a.0.total_cmp(&b.0));
    Plan {
        actions,
        episodes,
        operation,
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Harm {
    return_dry_s: f64,
    tank_spilled_l: f64,
    spilled_l: f64,
    makeup_dry_s: f64,
}

struct Finding {
    seed: u64,
    detail: String,
}

#[derive(Default)]
struct Findings(BTreeMap<String, (usize, Finding)>);

impl Findings {
    fn add(&mut self, signature: String, seed: u64, detail: String) {
        let entry = self
            .0
            .entry(signature)
            .or_insert_with(|| (0, Finding { seed, detail }));
        entry.0 += 1;
    }
}

fn kinds(plan: &Plan, upto_s: f64) -> String {
    let mut kinds: Vec<Kind> = plan
        .episodes
        .iter()
        .filter(|episode| episode.from_s <= upto_s)
        .map(|episode| episode.kind)
        .collect();
    kinds.sort();
    kinds.dedup();
    format!("{kinds:?}")
}

fn water_change(status: &PumpsStatus) -> String {
    status.last_water_change.map_or_else(
        || "no water change record".to_string(),
        |record| {
            let short = if record.refill_ran_s < 196 {
                "short refill"
            } else {
                "full refill"
            };
            format!("water change {:?} {short}", record.result)
        },
    )
}

fn story(plan: &Plan) -> String {
    let mut lines = vec![format!("operation {:?}", plan.operation)];
    let mut episodes: Vec<&Episode> = plan.episodes.iter().collect();
    episodes.sort_by(|a, b| a.from_s.total_cmp(&b.from_s));
    for episode in episodes {
        lines.push(format!(
            "{:?} {:.1}..{:.1} {}",
            episode.kind, episode.from_s, episode.to_s, episode.note
        ));
    }
    lines.join("; ")
}

async fn scenario(seed: u64, findings: &mut Findings, trace: bool) {
    let plan = plan(seed);
    let options = Options {
        sensors: Sensors::Filtered(FIRMWARE_FILTER),
        ..Options::DEFAULT.manual()
    };
    let mut aquarium = Aquarium::new(Layout::REAL.with_reservoir(RESERVOIR_L));
    aquarium.floats = Some(FloatRig::WIRED);
    let mut sim = Sim::start_on(aquarium, options).await;
    sim.water().seed(seed);
    sim.service
        .apply_settings(settings())
        .expect("settings accepted");

    let mut next = 0;
    let mut down = false;
    let mut started = false;
    let mut evaporated = false;
    let mut operated = false;
    let mut healed = false;
    let mut calm_since = 0.0_f64;
    let mut harm = Harm::default();
    let mut reported: Vec<&'static str> = Vec::new();
    let mut last_line = String::new();
    let mut refused: Option<PumpId> = None;
    let steps = (END_AT_S / STEP_S) as u64;

    for step in 0..steps {
        let t = step as f64 * STEP_S;

        if !evaporated && t >= WARMUP_S - 10.0 {
            evaporated = true;
            sim.water().evaporate(5.0);
        }

        if !started && t >= WARMUP_S {
            started = true;
            let outcome = match plan.operation {
                Some(OperationKind::WaterChange) => sim.service.start_water_change(plan_for_run()),
                Some(OperationKind::TopOff) => sim.service.start_top_off(60),
                Some(OperationKind::FullDrain | OperationKind::FullFill) | None => Ok(()),
            };
            if let Err(error) = outcome {
                findings.add(
                    format!("operation refused on a healthy rig: {error:?}"),
                    seed,
                    story(&plan),
                );
            }
        }

        while next < plan.actions.len() && plan.actions[next].0 <= t && !healed {
            let (_, action) = plan.actions[next];
            next += 1;
            match action {
                Action::Sensor(role, fault) => sim.water().faults[role.index()] = fault,
                Action::Outage(on) => sim.water().outage = on,
                Action::RefuseOff(id) => {
                    refused = id;
                    sim.relays.refuse_off(id);
                }
                Action::RefuseWrites(on) => {
                    sim.store.refuse(if on { Some(|_, _| true) } else { None })
                }
                Action::Down { power } => {
                    if !down {
                        sim.crash(power);
                        down = true;
                    }
                }
                Action::Up { synced } => {
                    if down {
                        sim.boot_up(synced).await;
                        down = false;
                    }
                }
                Action::Damage(record) => sim.store.seed(record, b"not json"),
                Action::Float(role, fault) => {
                    if let Some(floats) = &mut sim.water().floats {
                        floats.faults[role.index()] = fault;
                    }
                }
                Action::FloatsDead(dead) => {
                    if let Some(floats) = &mut sim.water().floats {
                        floats.dead = dead;
                    }
                }
                Action::FloatPower(lost) => {
                    if let Some(floats) = &mut sim.water().floats {
                        floats.power_lost = lost;
                    }
                }
            }
        }

        if !healed && t >= HEAL_AT_S {
            healed = true;
            sim.water().faults = [None; WaterLevelRole::COUNT];
            sim.water().outage = false;
            sim.relays.refuse_off(None);
            refused = None;
            sim.store.refuse(None);
            sim.water().floats = Some(FloatRig::WIRED);
            if down {
                sim.boot_up(true).await;
                down = false;
            }
            sim.clock.sync();
            sim.water().refill_reservoir(RESERVOIR_L);
        }

        if !operated && t >= OPERATOR_AT_S {
            operated = true;
            let status = sim.service.status();
            if status.operation.state == OperationState::Suspended {
                let kind = plan.operation.unwrap_or(OperationKind::WaterChange);
                if let Err(error) = sim.service.resume(kind) {
                    let cancelled = sim.service.cancel(kind);
                    findings.add(
                        format!("healed rig refuses resume: {error:?}, cancel {cancelled:?}"),
                        seed,
                        story(&plan),
                    );
                }
            }
        }

        sim.step().await;

        let active = !healed
            && plan
                .episodes
                .iter()
                .any(|episode| t >= episode.from_s && t <= episode.to_s + 1.0);
        if active || down {
            calm_since = t;
        }

        let status = sim.service.status();
        let water = sim.water();

        if trace {
            let sensors =
                sim.published()
                    .sensors
                    .map(|reading| match (reading.state, reading.faulty) {
                        (WaterLevelState::Wet, false) => 'W',
                        (WaterLevelState::Dry, false) => '.',
                        (WaterLevelState::Wet, true) => 'F',
                        (WaterLevelState::Dry, true) => 'f',
                    });
            let line = format!(
                "down {down} pending {} pumps {:?} op {:?} blocked [{:?} {:?} {:?}] suspect {} hold {} sensors {}",
                status.refill_pending,
                water.pumps,
                status.operation.state,
                status.channels.return_pump.blocked_by,
                status.channels.makeup.blocked_by,
                status.channels.drain.blocked_by,
                status.level_sensors_suspect,
                status.return_held_after_drain,
                sensors.iter().collect::<String>(),
            );
            if line != last_line {
                println!(
                    "{t:8.1} {line} tank {:.1} rc {:.1}cm dry {:.1} spill {:.2}/{:.2}",
                    water.tank_l,
                    water.return_level_cm(),
                    water.return_dry_s,
                    water.spilled_l,
                    water.tank_spilled_l
                );
                last_line = line;
            }
        }

        let context = kinds(&plan, t);
        let mut flag = |name: &'static str, signature: String, detail: String| {
            if !reported.contains(&name) {
                reported.push(name);
                findings.add(
                    signature,
                    seed,
                    format!("t={t:.1} {detail} | {}", story(&plan)),
                );
            }
        };

        if water.pumps[PumpId::Makeup.index()] && water.pumps[PumpId::Drain.index()] {
            flag(
                "both",
                format!("makeup and drain both on {context}"),
                String::new(),
            );
        }
        if !down
            && water.pumps[PumpId::Return.index()]
            && water.pumps[PumpId::Drain.index()]
            && status.channels.drain.fault.is_none()
            && status.channels.return_pump.fault.is_none()
        {
            flag(
                "overlap",
                format!("return and drain both on {context}"),
                String::new(),
            );
        }
        if water.return_dry_s > 10.0 && harm.return_dry_s <= 10.0 {
            let cause = if refused == Some(PumpId::Return) {
                "return relay refuses off"
            } else if water.floats.is_some_and(|floats| {
                floats.faults[FloatRole::SumpMin.index()] == Some(FloatFault::StuckOk)
            }) {
                "sump minimum float stuck ok"
            } else if water.faults[WaterLevelRole::SumpPump.index()].is_some() {
                "sump pump sensor faulted"
            } else if down {
                "controller down"
            } else if water.outage {
                "no readings"
            } else if status.level_sensors_suspect {
                "harness suspect"
            } else {
                "SENSORS OK"
            };
            flag(
                "return_dry",
                format!("return ran dry: {cause}, {}", water_change(&status)),
                format!("{context} {}", water.describe()),
            );
        }
        if water.tank_spilled_l > 0.5 && harm.tank_spilled_l <= 0.5 {
            flag(
                "tank_spill",
                format!("tank spilled {context}"),
                water.describe(),
            );
        }
        if water.spilled_l > 0.5 && harm.spilled_l <= 0.5 {
            flag(
                "sump_spill",
                format!("sump spilled {context}"),
                water.describe(),
            );
        }
        if water.makeup_dry_s > 10.0 && harm.makeup_dry_s <= 10.0 {
            flag(
                "makeup_dry",
                format!("makeup ran dry over 10 s {context}"),
                water.describe(),
            );
        }
        harm = Harm {
            return_dry_s: water.return_dry_s,
            tank_spilled_l: water.tank_spilled_l,
            spilled_l: water.spilled_l,
            makeup_dry_s: water.makeup_dry_s,
        };

        let sump_has_water = water.return_level_cm() > water.layout.sump_pump.height_cm + 1.0;
        if t - calm_since > CALM_S
            && !down
            && status.operation.state == OperationState::Idle
            && !status.channels.return_pump.on
            && sump_has_water
        {
            flag(
                "return_off",
                format!(
                    "return off on a calm idle rig: {:?}, hold {}, {}",
                    status.channels.return_pump.blocked_by,
                    status.return_held_after_drain,
                    water_change(&status)
                ),
                format!("{context} {}", water.describe()),
            );
        }
    }

    let status = sim.service.status();
    if status.operation.state != OperationState::Idle {
        findings.add(
            format!(
                "operation stuck {:?} long after healing",
                status.operation.state
            ),
            seed,
            story(&plan),
        );
    }
    if status.channels.makeup.on || status.channels.drain.on {
        findings.add(
            "a water mover still on at the end".into(),
            seed,
            story(&plan),
        );
    }
    if !status.channels.return_pump.on || status.circulation_starved {
        let before = format!(
            "return {} {:?}, starved {}, {}",
            status.channels.return_pump.on,
            status.channels.return_pump.blocked_by,
            status.circulation_starved,
            water_change(&status)
        );
        let top_off = sim.service.start_top_off(600);
        sim.run_for(Duration::from_secs(1500)).await;
        let after = sim.service.status();
        let recovered = after.channels.return_pump.on && !after.circulation_starved;
        findings.add(
            format!("end: {before} -> manual top-off {top_off:?} recovers {recovered}"),
            seed,
            format!("{} | {}", sim.water().describe(), story(&plan)),
        );
    }
    sim.crash(false);
}

fn env(name: &str) -> Option<u64> {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse().ok())
}

#[tokio::test(start_paused = true)]
#[ignore = "exploratory fault sweep"]
async fn chaos() {
    LocalSet::new()
        .run_until(async {
            let mut findings = Findings::default();
            if let Some(seed) = env("CHAOS_SEED") {
                scenario(seed, &mut findings, true).await;
            } else {
                let from = env("CHAOS_FROM").unwrap_or(0);
                let seeds = env("CHAOS_SEEDS").unwrap_or(20);
                for seed in from..from + seeds {
                    scenario(seed, &mut findings, false).await;
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            }
            let mut ordered: Vec<_> = findings.0.into_iter().collect();
            ordered.sort_by_key(|entry| std::cmp::Reverse(entry.1 .0));
            println!("{} signatures", ordered.len());
            for (signature, (count, first)) in ordered {
                println!(
                    "[{count}x] {signature}\n      seed {}: {}",
                    first.seed, first.detail
                );
            }
        })
        .await;
}
