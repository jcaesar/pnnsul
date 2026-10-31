use std::{
    fs,
    time::{Duration, Instant},
};
use wayland_client::{
    globals::{registry_queue_init, GlobalListContents},
    protocol::{wl_registry, wl_seat},
    Connection, Dispatch, QueueHandle,
};
use wayland_protocols::ext::idle_notify::v1::client::{
    ext_idle_notification_v1::{self as notif, ExtIdleNotificationV1},
    ext_idle_notifier_v1::{self as notifier, ExtIdleNotifierV1},
};

struct Settings {
    idle_timeout: Duration,
    debounce: Duration,
    threshold_divisor: f64,
    poll_interval: Duration,
}

fn env_secs(name: &str, default: u64) -> u64 {
    match std::env::var(name) {
        Ok(v) => v.trim().parse().unwrap_or_else(|e| {
            panic!("invalid {name}: {e:?} (expected a non-negative integer number of seconds)")
        }),
        Err(_) => default,
    }
}

fn load_settings() -> Settings {
    let threshold_divisor = match std::env::var("SLEEPIER_THRESHOLD_DIVISOR") {
        Ok(v) => v.trim().parse().unwrap_or_else(|e| {
            panic!("invalid SLEEPIER_THRESHOLD_DIVISOR: {e:?} (expected a positive number)")
        }),
        Err(_) => 6000.0,
    };
    Settings {
        idle_timeout: Duration::from_secs(env_secs("SLEEPIER_IDLE_TIMEOUT_SECS", 150)),
        debounce: Duration::from_secs(env_secs("SLEEPIER_DEBOUNCE_SECS", 240)),
        threshold_divisor,
        poll_interval: Duration::from_secs(env_secs("SLEEPIER_POLL_INTERVAL_SECS", 60)),
    }
}

#[derive(Default)]
struct State {
    last_suspend: Option<Instant>,
    idle_since: Option<Instant>,
    bat_paths: Vec<std::path::PathBuf>,
    ac_paths: Vec<std::path::PathBuf>,
    idle_timeout: Duration,
}

impl Dispatch<ExtIdleNotifierV1, ()> for State {
    fn event(
        _state: &mut Self,
        _proxy: &ExtIdleNotifierV1,
        _event: notifier::Event,
        _data: &(),
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtIdleNotificationV1, ()> for State {
    fn event(
        state: &mut Self,
        _proxy: &ExtIdleNotificationV1,
        event: notif::Event,
        _data: &(),
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
        match event {
            notif::Event::Idled {} => {
                let now = Instant::now();
                let idle_since = now.checked_sub(state.idle_timeout).unwrap_or(now);
                state.idle_since = Some(idle_since);
            }
            notif::Event::Resumed {} => {
                state.idle_since = None;
                state.last_suspend = None;
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        _state: &mut Self,
        _proxy: &wl_seat::WlSeat,
        _event: wl_seat::Event,
        _data: &(),
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _state: &mut Self,
        _registry: &wl_registry::WlRegistry,
        _event: wl_registry::Event,
        _globals: &GlobalListContents,
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
    }
}

fn is_charging(paths: &[std::path::PathBuf]) -> bool {
    for path in paths {
        let s = fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
        if s.trim() == "1" {
            return true;
        }
    }
    false
}

fn battery_fraction(paths: &[std::path::PathBuf]) -> f64 {
    for path in paths {
        let s = fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
        let pct = s.trim().parse::<u8>().unwrap_or_else(|e| {
            panic!(
                "failed to parse battery capacity in {}: {e}",
                path.display()
            )
        });
        return (pct as f64) / 100.0;
    }
    1.0
}

fn suspend() -> std::process::ExitStatus {
    std::process::Command::new("systemctl")
        .arg("suspend")
        .status()
        .expect("systemctl suspend failed")
}

fn idle_poll(state: &mut State, settings: &Settings) {
    let Some(idle_since) = state.idle_since else {
        return;
    };
    let batt = battery_fraction(&state.bat_paths);
    let idle_secs = idle_since.elapsed().as_secs_f64();
    let threshold = idle_secs / settings.threshold_divisor;
    eprintln!("idle, batt={batt:.3} threshold={threshold:.3}");
    if batt > threshold {
        return;
    }
    if is_charging(&state.ac_paths) {
        eprintln!("charging; not suspending");
        return;
    }
    if state
        .last_suspend
        .is_some_and(|t| t.elapsed() < settings.debounce)
    {
        eprintln!("within debounce window; not suspending");
        return;
    }
    eprintln!("suspending due to low battery and idle");
    let status = suspend();
    if status.success() {
        state.last_suspend = Some(Instant::now());
    } else {
        eprintln!("systemctl suspend exited with {status}");
    }
}

fn main() {
    let settings = load_settings();
    let mut state = State::default();
    state.idle_timeout = settings.idle_timeout;
    let power_supply = fs::read_dir("/sys/class/power_supply")
        .expect("Cannot enumerate power devices in /sys/class/power_supply")
        .flatten()
        .filter(|e| e.file_type().ok().map(|t| t.is_dir()).unwrap_or(false))
        .map(|e| e.path());
    for p in power_supply {
        let ac = p.join("online");
        if ac.is_file() {
            state.ac_paths.push(ac);
        }
        let bat = p.join("capacity");
        if bat.is_file() {
            state.bat_paths.push(bat);
        }
    }

    let conn = Connection::connect_to_env()
        .expect("could not connect to the Wayland compositor (is WAYLAND_DISPLAY set?)");
    let (globals, mut queue) =
        registry_queue_init::<State>(&conn).expect("failed to initialize the Wayland registry");
    let qh = queue.handle();

    let seat: wl_seat::WlSeat = globals
        .bind::<wl_seat::WlSeat, State, ()>(&qh, 1..=1, ())
        .expect("compositor advertises no wl_seat");
    let notifier: ExtIdleNotifierV1 = globals
        .bind::<ExtIdleNotifierV1, State, ()>(&qh, 1..=1, ())
        .expect("compositor does not support ext_idle_notify_v1 (sway/niri only)");

    // Register the idle timeout, the same call swayidle's
    // register_timeout() makes.
    let timeout_ms: u32 = u32::try_from(settings.idle_timeout.as_secs() as u64 * 1000)
        .expect("SLEEPIER_IDLE_TIMEOUT_SECS too large for the idle-notify protocol");
    notifier.get_idle_notification(timeout_ms, &seat, &qh, ());

    // The Idled event fires only once per idle period, but charging state
    // and battery can change while we're idle (e.g. plugged in and out),
    // so poll periodically instead of reacting only to Idled/Resumed.
    let poll_timeout = rustix::event::Timespec {
        tv_sec: settings.poll_interval.as_secs() as i64,
        tv_nsec: 0,
    };
    loop {
        queue
            .dispatch_pending(&mut state)
            .expect("failed to dispatch Wayland events");
        queue.flush().expect("failed to flush the Wayland socket");

        let Some(guard) = queue.prepare_read() else {
            continue;
        };
        let conn_fd = guard.connection_fd();
        let mut fds = [rustix::event::PollFd::new(
            &conn_fd,
            rustix::event::PollFlags::IN,
        )];
        let rc = rustix::event::poll(&mut fds, Some(&poll_timeout));
        match rc {
            Ok(0) => {
                // Timeout: no Wayland events, run the periodic idle check.
                drop(guard);
                idle_poll(&mut state, &settings);
            }
            Ok(_) => {
                guard
                    .read()
                    .map_err(|e| e.to_string())
                    .expect("failed to read from the Wayland socket");
            }
            Err(e) => {
                if e.kind() != std::io::ErrorKind::Interrupted {
                    eprintln!("poll failed: {e}");
                }
            }
        }
    }
}
