use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle,
    globals::{registry_queue_init, GlobalListContents},
    protocol::{wl_registry, wl_seat},
};
use wayland_protocols::ext::idle_notify::v1::client::{
    ext_idle_notification_v1::{self as notif, ExtIdleNotificationV1},
    ext_idle_notifier_v1::{self as notifier, ExtIdleNotifierV1},
};

const TIMEOUT_MS: u32 = 60_000;

struct State;

impl Dispatch<ExtIdleNotifierV1, ()> for State {
    fn event(
        _state: &mut Self,
        _proxy: &ExtIdleNotifierV1,
        _event: notifier::Event,
        _data: &(),
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
        // The manager's `new_idle_notification` event installs the listener; nothing to do here.
    }
}

impl Dispatch<ExtIdleNotificationV1, ()> for State {
    fn event(
        _state: &mut Self,
        _proxy: &ExtIdleNotificationV1,
        event: notif::Event,
        _data: &(),
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
        match event {
            notif::Event::Idled {} => println!("idle for 60 seconds"),
            notif::Event::Resumed {} => println!("active"),
            notif::Event::Destroy {} => {}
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
        // Seat/manager are bound at startup; nothing to do on dynamic registry changes.
    }
}

fn main() {
    let conn = Connection::connect_to_env()
        .expect("could not connect to the Wayland compositor (is WAYLAND_DISPLAY set?)");
    let (globals, mut queue) =
        registry_queue_init::<State>(&conn).expect("failed to initialize the Wayland registry");
    let qh = queue.handle();

    let seat: wl_seat::WlSeat = globals
        .bind::<wl_seat::WlSeat, State, ()>(&qh, 1..=1, ())
        .expect("compositor advertises no wl_seat");
    let notifier: ExtIdleNotifierV1 = globals
        .bind::<ExtIdleNotifierV1, State, ()>(&qh, 1..=ExtIdleNotifierV1::interface.version, ())
        .expect("compositor does not support ext_idle_notify_v1 (sway/niri only)");

    // Register a 60-second idle timeout, the same call swayidle's
    // register_timeout() makes.
    notifier.get_idle_notification(TIMEOUT_MS, &seat, &qh, ());

    loop {
        queue.blocking_dispatch(&mut State).expect("failed to dispatch Wayland events");
    }
}
