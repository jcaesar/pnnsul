use std::cell::Cell;
use std::mem::ManuallyDrop;

use wayland_client::backend::ObjectId;
use wayland_client::{
    globals::Queryable, EventQueue, WlGlobal, WlRegistry, WlSeat,
};
use wayland_protocols::ext::idle_notify::v1::client::{
    ext_idle_notification_v1::ExtIdleNotificationV1,
    ext_idle_notify_manager_v1::{
        ExtIdleNotifyManagerV1, ExtIdleNotifyManagerV1Listener,
    },
};

struct State {
    seat: WlSeat,
    manager: ExtIdleNotifyManagerV1,
    pending_seat: ManuallyDrop<ExtIdleNotificationV1>,
}

impl WlRegistryListener for State {
    fn global(
        &mut self,
        _display: &wayland_client::Display,
        global: WlGlobal,
        _interface: String,
        _version: u32,
        _name: ObjectId,
    ) {
        let qh = self.queue_handle();
        if self.seat.is_none() && global.interface_name() == "wl_seat" {
            self.seat = Some(global.bind(1, &qh, ())
                .expect("failed to bind wl_seat"));
        }
        if self.manager.is_none()
            && global.interface_name() == "ext_idle_notify_manager_v1"
        {
            self.manager = Some(
                global
                    .bind(
                        1,
                        &qh,
                        ManagerUdata {
                            queue: self.queue_handle().clone(),
                            pending: Cell::default(),
                        },
                    )
                    .expect("failed to bind ext_idle_notify_manager_v1"),
            );
        }
    }

    fn global_remove(&mut self, _display: &wayland_client::Display, _global: WlGlobal) {}
}

#[derive(Clone)]
struct ManagerUdata {
    queue: wayland_client::QueueHandle<()>,
    pending: Cell<Option<ExtIdleNotificationV1>>,
}

impl ExtIdleNotifyManagerV1Listener for ManagerUdata {
    fn new_idle_notification(&mut self, _manager: &ExtIdleNotifyManagerV1, notification: ExtIdleNotificationV1) {
        self.pending.set(Some(notification));
        self.queue.prepare_read().expect("failed to prepare read");
    }
}

fn main() {
    let display = wayland_client::Display::connect().expect("failed to connect to wayland display");
    let mut queue: EventQueue<State> = EventQueue::new();

    let state = &mut queue;
    state.insert(|state: &mut State| {
        let qh = state.queue_handle();
        // Bind both globals in one registry round-trip.
        let (seat, manager) = registry_bind(&display, &qh, ())
            .expect("compositor lacks wl_seat or ext_idle_notify_manager_v1");
        state.seat = seat;
        state.manager = manager;
        (seat, manager)
    });
    let (seat, manager) = state.take().expect("missing seat/manager");

    // Register a 60 second idle timeout.
    let notification = manager.get_idle_notification(60_000, &seat, &queue, ());
    println!("registered 60s idle timeout");

    loop {
        queue
            .blocking_dispatch::<()>(
                &mut (),
            )
            .expect("failed to dispatch");
        let event = queue.prepare_read().expect("failed to prepare read").wait(None);
        match event {
            Event::Idled => {
                println!("idle for 60 seconds");
            }
            Event::Resumed => {
                println!("active");
            }
            _ => {}
        }
    }
}
