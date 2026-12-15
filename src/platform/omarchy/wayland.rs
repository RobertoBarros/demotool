use std::{
    path::Path,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_compositor, delegate_layer, delegate_output, delegate_pointer, delegate_registry,
    delegate_seat, delegate_shm,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
    },
    shm::{
        Shm, ShmHandler,
        slot::{Buffer, SlotPool},
    },
};
use tiny_skia::{PixmapMut, Transform};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop,
    globals::registry_queue_init,
    protocol::{
        wl_output::Transform as OutputTransform, wl_output::WlOutput, wl_pointer::WlPointer,
        wl_seat::WlSeat, wl_shm::Format, wl_surface::WlSurface,
    },
};
use wayland_protocols::{
    wp::fractional_scale::v1::client::{
        wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
        wp_fractional_scale_v1::{self, WpFractionalScaleV1},
    },
    wp::viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
};
use wayland_protocols_hyprland::{
    global_shortcuts::v1::client::{
        hyprland_global_shortcut_v1::{self, HyprlandGlobalShortcutV1},
        hyprland_global_shortcuts_manager_v1::HyprlandGlobalShortcutsManagerV1,
    },
    lock_notify::v1::client::{
        hyprland_lock_notification_v1::{self, HyprlandLockNotificationV1},
        hyprland_lock_notifier_v1::HyprlandLockNotifierV1,
    },
};

use demotool::core::{
    app::{DirtyScreens, MenuCommand, MenuResult, Session},
    drawing::{Point, Screen},
    paint,
    settings::Settings,
};

#[derive(Clone, Copy)]
enum Shortcut {
    Draw,
    Stop,
    Edit,
    OptionReleased,
}

struct Overlay {
    layer: LayerSurface,
    viewport: WpViewport,
    fractional_scale: Option<WpFractionalScaleV1>,
    scale: Option<u32>,
    size: Option<(u32, u32)>,
}

impl Drop for Overlay {
    fn drop(&mut self) {
        if let Some(scale) = self.fractional_scale.take() {
            scale.destroy();
        }
        self.viewport.destroy();
    }
}

struct Monitor {
    output: WlOutput,
    canvas: Option<Overlay>,
    input: Option<Overlay>,
    dirty: bool,
    waiting_for_frame: bool,
}

impl Monitor {
    fn screen(&self) -> Screen {
        self.output.id().protocol_id()
    }

    fn contains_input_point(&self, Point(x, y): Point) -> bool {
        self.input
            .as_ref()
            .and_then(|input| input.size)
            .is_some_and(|(w, h)| x >= 0.0 && x < w as f32 && y >= 0.0 && y < h as f32)
    }
}

pub struct App {
    pub exit: bool,
    session: Session,
    monitors: Vec<Monitor>,
    pointers: Vec<(WlSeat, WlPointer)>,
    compositor: CompositorState,
    layer_shell: LayerShell,
    viewporter: WpViewporter,
    fractional_scale: Option<WpFractionalScaleManagerV1>,
    registry: RegistryState,
    seats: SeatState,
    outputs: OutputState,
    shm: Shm,
    pool: SlotPool,
    input_buffer: Buffer,
    _shortcuts: [HyprlandGlobalShortcutV1; 4],
    _lock_notification: HyprlandLockNotificationV1,
    error: Option<anyhow::Error>,
}

impl App {
    pub fn connect(
        connection: &Connection,
        settings: Settings,
    ) -> Result<(Self, EventQueue<Self>)> {
        let (globals, queue) = registry_queue_init(connection)?;
        let qh = queue.handle();
        let shm = Shm::bind(&globals, &qh).context("memória compartilhada Wayland indisponível")?;
        let mut pool = SlotPool::new(4096, &shm)?;
        let (input_buffer, bytes) = pool.create_buffer(1, 1, 4, Format::Argb8888)?;
        bytes.fill(0);
        let shortcut_manager: HyprlandGlobalShortcutsManagerV1 = globals
            .bind(&qh, 1..=1, ())
            .context("atalhos globais do Hyprland indisponíveis")?;
        let shortcuts = [
            (
                Shortcut::Draw,
                "draw",
                "Apontar e desenhar com o botão esquerdo",
                "Option + Q",
            ),
            (
                Shortcut::Stop,
                "stop",
                "Finalizar atalhos ao recarregar a configuração",
                "",
            ),
            (
                Shortcut::Edit,
                "edit",
                "Desfazer traço ou segurar para apagar tudo",
                "Option + `",
            ),
            (
                Shortcut::OptionReleased,
                "option-released",
                "Finalizar atalhos ao soltar Option",
                "Soltar Option esquerdo",
            ),
        ]
        .map(|(action, id, description, trigger)| {
            shortcut_manager.register_shortcut(
                id.into(),
                "demotool".into(),
                description.into(),
                trigger.into(),
                &qh,
                action,
            )
        });
        let lock_notifier: HyprlandLockNotifierV1 = globals
            .bind(&qh, 1..=1, ())
            .context("notificações de bloqueio do Hyprland indisponíveis")?;
        let lock_notification = lock_notifier.get_lock_notification(&qh, ());

        let app = Self {
            exit: false,
            session: Session::new(settings),
            monitors: Vec::new(),
            pointers: Vec::new(),
            compositor: CompositorState::bind(&globals, &qh)?,
            layer_shell: LayerShell::bind(&globals, &qh)?,
            viewporter: globals.bind(&qh, 1..=1, ())?,
            fractional_scale: globals.bind(&qh, 1..=1, ()).ok(),
            registry: RegistryState::new(&globals),
            seats: SeatState::new(&globals, &qh),
            outputs: OutputState::new(&globals, &qh),
            shm,
            pool,
            input_buffer,
            _shortcuts: shortcuts,
            _lock_notification: lock_notification,
            error: None,
        };
        Ok((app, queue))
    }

    fn overlay(&self, output: &WlOutput, input: bool, qh: &QueueHandle<Self>) -> Result<Overlay> {
        let surface = self.compositor.create_surface(qh);
        let namespace = if input {
            "demotool-input"
        } else {
            "demotool-canvas"
        };
        let layer = self.layer_shell.create_layer_surface(
            qh,
            surface,
            Layer::Overlay,
            Some(namespace),
            Some(output),
        );
        layer.set_anchor(Anchor::all());
        layer.set_size(0, 0);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        let surface = layer.wl_surface();
        let viewport = self.viewporter.get_viewport(surface, qh, ());
        let fractional_scale = if input {
            None
        } else {
            let region = Region::new(&self.compositor)?;
            surface.set_input_region(Some(region.wl_region()));
            self.fractional_scale
                .as_ref()
                .map(|manager| manager.get_fractional_scale(surface, qh, surface.clone()))
        };
        layer.commit();
        Ok(Overlay {
            layer,
            viewport,
            fractional_scale,
            scale: None,
            size: None,
        })
    }

    pub fn dispatch_timeout(&self) -> Option<Duration> {
        self.session.edit_timeout(Instant::now())
    }

    pub fn update(&mut self, qh: &QueueHandle<Self>) -> Result<()> {
        if let Some(error) = self.error.take() {
            return Err(error);
        }

        let edit = self.session.poll_edit(Instant::now());
        if edit.stopped_draw {
            self.drop_input_surfaces();
        }
        if edit.changed {
            self.mark_dirty(DirtyScreens::All);
        }

        for index in 0..self.monitors.len() {
            let mon = &self.monitors[index];
            let input = self.session.capture_active();
            let visible = self.session.screen_visible(mon.screen());

            if input && mon.input.is_none() {
                self.monitors[index].input = Some(self.overlay(&mon.output, true, qh)?);
            } else if !input {
                self.monitors[index].input = None;
            }

            let mon = &self.monitors[index];
            if visible && mon.canvas.is_none() {
                let canvas = self.overlay(&mon.output, false, qh)?;
                self.monitors[index].canvas = Some(canvas);
                self.monitors[index].dirty = true;
                self.monitors[index].waiting_for_frame = false;
            } else if !visible {
                self.monitors[index].canvas = None;
            }

            let mon = &mut self.monitors[index];
            if !mon.dirty || mon.waiting_for_frame {
                continue;
            }
            let Some(canvas) = &mon.canvas else { continue };
            let Some((width, height)) = canvas.size else {
                continue;
            };
            let surface = canvas.layer.wl_surface();
            let scale = canvas
                .scale
                .map(|scale| scale as f32 / 120.0)
                .unwrap_or_else(|| {
                    self.outputs
                        .info(&mon.output)
                        .map_or(1.0, |info| info.scale_factor.max(1) as f32)
                });
            let pixel_width = (width as f32 * scale).round().max(1.0) as u32;
            let pixel_height = (height as f32 * scale).round().max(1.0) as u32;
            let (buffer, bytes) = self.pool.create_buffer(
                pixel_width as i32,
                pixel_height as i32,
                pixel_width as i32 * 4,
                Format::Argb8888,
            )?;
            bytes.fill(0);
            #[cfg(target_endian = "big")]
            compile_error!("demotool requires a little-endian Wayland host");
            let mut pixels = PixmapMut::from_bytes(bytes, pixel_width, pixel_height)
                .context("tamanho inválido do buffer Wayland")?;
            paint::render(
                &mut pixels,
                self.session.drawing(),
                mon.screen(),
                Transform::from_scale(
                    pixel_width as f32 / width as f32,
                    pixel_height as f32 / height as f32,
                ),
            );
            canvas.viewport.set_destination(width as i32, height as i32);
            buffer.attach_to(surface)?;
            surface.damage_buffer(0, 0, pixel_width as i32, pixel_height as i32);
            surface.frame(qh, surface.clone());
            canvas.layer.commit();
            mon.dirty = false;
            mon.waiting_for_frame = true;
        }
        Ok(())
    }

    pub fn handle_menu_command(
        &mut self,
        command: MenuCommand,
        settings_path: &Path,
    ) -> MenuResult {
        let result = self.session.handle_menu_command(command, settings_path);
        match &result {
            MenuResult::Updated { redraw: true, .. } => self.mark_dirty(DirtyScreens::All),
            MenuResult::Quit => self.exit = true,
            MenuResult::Updated { redraw: false, .. } | MenuResult::SaveFailed(_) => {}
        }
        result
    }

    fn mark_dirty(&mut self, dirty: DirtyScreens) {
        for monitor in &mut self.monitors {
            monitor.dirty |= dirty.includes(monitor.screen());
        }
    }

    fn drop_input_surfaces(&mut self) {
        // Drop input surfaces before the next gesture so Wayland restores pointer focus.
        for monitor in &mut self.monitors {
            monitor.input = None;
        }
    }

    fn finish_hold(&mut self) {
        if self.session.stop_draw() {
            self.drop_input_surfaces();
            self.mark_dirty(DirtyScreens::All);
        }
    }

    fn canvas_for(&mut self, surface: &WlSurface) -> Option<&mut Monitor> {
        self.monitors.iter_mut().find(|monitor| {
            monitor
                .canvas
                .as_ref()
                .is_some_and(|canvas| canvas.layer.wl_surface() == surface)
        })
    }

    fn pointer_location(&self, source: &Monitor, point: Point) -> (Screen, Point) {
        let local = (source.screen(), point);
        if source.contains_input_point(point) || self.monitors.len() == 1 {
            return local;
        }

        // During a button grab, Wayland keeps reporting positions relative to
        // the starting surface even after the pointer crosses an output edge.
        let Some(origin) = self.output_origin(source) else {
            return local;
        };
        let global = Point(point.0 + origin.0, point.1 + origin.1);
        self.monitors
            .iter()
            .find_map(|mon| {
                let origin = self.output_origin(mon)?;
                let point = Point(global.0 - origin.0, global.1 - origin.1);
                mon.contains_input_point(point)
                    .then(|| (mon.screen(), point))
            })
            .unwrap_or(local)
    }

    fn output_origin(&self, monitor: &Monitor) -> Option<Point> {
        let info = self.outputs.info(&monitor.output)?;
        let (x, y) = info.logical_position.unwrap_or(info.location);
        Some(Point(x as f32, y as f32))
    }
}

impl Dispatch<HyprlandGlobalShortcutV1, Shortcut> for App {
    fn event(
        state: &mut Self,
        _: &HyprlandGlobalShortcutV1,
        event: hyprland_global_shortcut_v1::Event,
        shortcut: &Shortcut,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if state.session.locked() {
            return;
        }
        use hyprland_global_shortcut_v1::Event::{Pressed, Released};
        match (shortcut, event) {
            (Shortcut::Draw, Pressed { .. }) => {
                state.session.start_draw();
            }
            (Shortcut::Draw, Released { .. }) => state.finish_hold(),
            (Shortcut::Stop, Pressed { .. } | Released { .. }) => {
                if state.session.cancel_shortcuts() {
                    state.drop_input_surfaces();
                    state.mark_dirty(DirtyScreens::All);
                }
            }
            (Shortcut::OptionReleased, Pressed { .. } | Released { .. }) => {
                let edit = state.session.release_modifier(Instant::now());
                if edit.stopped_draw {
                    state.drop_input_surfaces();
                }
                if edit.changed {
                    state.mark_dirty(DirtyScreens::All);
                }
            }
            (Shortcut::Edit, Pressed { .. }) => {
                state.session.start_edit(Instant::now());
            }
            (Shortcut::Edit, Released { .. }) => {
                let edit = state.session.finish_edit(Instant::now());
                if edit.stopped_draw {
                    state.drop_input_surfaces();
                }
                if edit.changed {
                    state.mark_dirty(DirtyScreens::All);
                }
            }
            _ => (),
        }
    }
}

impl Dispatch<HyprlandLockNotificationV1, ()> for App {
    fn event(
        state: &mut Self,
        _: &HyprlandLockNotificationV1,
        event: hyprland_lock_notification_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use hyprland_lock_notification_v1::Event::{Locked, Unlocked};
        match event {
            Locked => {
                if state.session.set_locked(true) {
                    state.drop_input_surfaces();
                    state.mark_dirty(DirtyScreens::All);
                }
            }
            Unlocked => {
                state.session.set_locked(false);
            }
            _ => (),
        }
    }
}

impl Dispatch<WpFractionalScaleV1, WlSurface> for App {
    fn event(
        state: &mut Self,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        surface: &WlSurface,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let Some(mon) = state.canvas_for(surface) {
            let wp_fractional_scale_v1::Event::PreferredScale { scale } = event else {
                return;
            };
            if let Some(canvas) = &mut mon.canvas {
                canvas.scale = Some(scale);
                mon.dirty = true;
            }
        }
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        if let Some(mon) = self.canvas_for(layer.wl_surface()) {
            mon.canvas = None;
        } else if self.monitors.iter().any(|mon| {
            mon.input
                .as_ref()
                .is_some_and(|input| &input.layer == layer)
        }) {
            self.finish_hold();
        }
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        config: LayerSurfaceConfigure,
        _: u32,
    ) {
        let (width, height) = config.new_size;
        if width == 0 || height == 0 {
            self.error = Some(anyhow!(
                "o Hyprland retornou uma sobreposição sem dimensões"
            ));
            return;
        }
        if let Some(mon) = self.canvas_for(layer.wl_surface()) {
            if let Some(canvas) = &mut mon.canvas {
                canvas.size = Some((width, height));
                mon.dirty = true;
                // An output reconfigure can require a new buffer before another frame callback.
                mon.waiting_for_frame = false;
            }
        } else if let Some(input) = self
            .monitors
            .iter_mut()
            .filter_map(|mon| mon.input.as_mut())
            .find(|input| &input.layer == layer)
        {
            input.size = Some((width, height));
            input.viewport.set_destination(width as i32, height as i32);
            // The immutable transparent pixel can be shared across outputs.
            input
                .layer
                .wl_surface()
                .attach(Some(self.input_buffer.wl_buffer()), 0, 0);
            input.layer.wl_surface().damage_buffer(0, 0, 1, 1);
            input.layer.commit();
        }
    }
}

impl PointerHandler for App {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        pointer: &WlPointer,
        events: &[PointerEvent],
    ) {
        const BTN_LEFT: u32 = 0x110;

        if !self.session.capture_active() {
            return;
        }
        for event in events {
            let Some(mon) = self.monitors.iter().find(|mon| {
                mon.input
                    .as_ref()
                    .is_some_and(|input| input.layer.wl_surface() == &event.surface)
            }) else {
                continue;
            };
            let point = Point(event.position.0 as f32, event.position.1 as f32);
            let dirty = match event.kind {
                PointerEventKind::Enter { serial } => {
                    pointer.set_cursor(serial, None, 0, 0);
                    let (screen, point) = self.pointer_location(mon, point);
                    self.session.pointer_enter(screen, point)
                }
                PointerEventKind::Motion { .. } => {
                    let (screen, point) = self.pointer_location(mon, point);
                    self.session.pointer_move(screen, point)
                }
                PointerEventKind::Leave { .. } => self.session.pointer_leave(),
                PointerEventKind::Press {
                    button: BTN_LEFT, ..
                } => {
                    self.session.draw_button(true);
                    continue;
                }
                PointerEventKind::Release {
                    button: BTN_LEFT, ..
                } => {
                    self.session.draw_button(false);
                    continue;
                }
                _ => continue,
            };
            self.mark_dirty(dirty);
        }
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &WlSurface,
        _: i32,
    ) {
        if let Some(mon) = self.canvas_for(surface) {
            mon.dirty = true;
        }
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: OutputTransform,
    ) {
    }
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: &WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: &WlOutput,
    ) {
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &WlSurface, _: u32) {
        if let Some(mon) = self.canvas_for(surface) {
            mon.waiting_for_frame = false;
        }
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, output: WlOutput) {
        self.monitors.push(Monitor {
            output,
            canvas: None,
            input: None,
            dirty: false,
            waiting_for_frame: false,
        });
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, output: WlOutput) {
        if let Some(mon) = self.monitors.iter_mut().find(|mon| mon.output == output) {
            mon.dirty = true;
            mon.waiting_for_frame = false;
        }
    }

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: WlOutput) {
        if self.session.remove_screen(output.id().protocol_id()) {
            self.drop_input_surfaces();
        }
        self.monitors.retain(|mon| mon.output != output);
        self.mark_dirty(DirtyScreens::All);
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer {
            match self.seats.get_pointer(qh, &seat) {
                Ok(pointer) => self.pointers.push((seat, pointer)),
                Err(error) => self.error = Some(error.into()),
            }
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer {
            self.remove_pointer(&seat);
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: WlSeat) {
        self.remove_pointer(&seat);
    }
}

impl App {
    fn remove_pointer(&mut self, seat: &WlSeat) {
        if let Some(index) = self.pointers.iter().position(|(owner, _)| owner == seat) {
            self.finish_hold();
            let (_, pointer) = self.pointers.swap_remove(index);
            if pointer.version() >= 3 {
                pointer.release();
            }
        }
    }
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }

    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(App);
delegate_layer!(App);
delegate_output!(App);
delegate_pointer!(App);
delegate_registry!(App);
delegate_seat!(App);
delegate_shm!(App);
delegate_noop!(App: ignore HyprlandGlobalShortcutsManagerV1);
delegate_noop!(App: ignore HyprlandLockNotifierV1);
delegate_noop!(App: ignore WpFractionalScaleManagerV1);
delegate_noop!(App: ignore WpViewporter);
delegate_noop!(App: ignore WpViewport);
