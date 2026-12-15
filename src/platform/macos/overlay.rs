use std::ptr;

use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained, runtime::AnyObject};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSPanel, NSScreen, NSView, NSWindowCollectionBehavior,
    NSWindowLevel, NSWindowSharingType, NSWindowStyleMask,
};
use objc2_core_foundation::{CFData, CFRetained, CGPoint, CGRect};
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGDirectDisplayID,
    CGDisplayBounds, CGImage, CGImageAlphaInfo, CGImageByteOrderInfo, CGWindowLevelForKey,
    CGWindowLevelKey,
};
use objc2_foundation::{NSNumber, NSRect, NSString};
use objc2_quartz_core::{CALayer, CATransaction};
use tiny_skia::{PixmapMut, Transform};

use demotool::core::{
    app::{DirtyScreens, Session},
    drawing::{Drawing, Point, Screen},
    geometry::{ScreenRect, locate_point},
    paint,
};

define_class!(
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    #[name = "DemotoolOverlayPanel"]
    struct OverlayPanel;

    impl OverlayPanel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key_window(&self) -> bool {
            false
        }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main_window(&self) -> bool {
            false
        }

        #[unsafe(method(constrainFrameRect:toScreen:))]
        fn constrain_frame_rect(&self, frame_rect: NSRect, _screen: Option<&NSScreen>) -> NSRect {
            frame_rect
        }
    }
);

impl OverlayPanel {
    fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
        let alloc = mtm.alloc::<Self>();
        let panel: Retained<Self> = unsafe {
            msg_send![
                alloc,
                initWithContentRect: frame,
                styleMask: style,
                backing: NSBackingStoreType::Buffered,
                defer: false
            ]
        };
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(false);
        panel.setIgnoresMouseEvents(true);
        panel.setHidesOnDeactivate(false);
        panel.setCanHide(false);
        panel.setFloatingPanel(true);
        panel.setLevel(CGWindowLevelForKey(CGWindowLevelKey::ScreenSaverWindowLevelKey) as NSWindowLevel);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        panel.setSharingType(NSWindowSharingType::ReadOnly);
        unsafe {
            panel.setReleasedWhenClosed(false);
        }
        panel.setFrame_display(frame, false);
        panel
    }
}

struct ScreenDesc {
    screen: Screen,
    quartz_bounds: CGRect,
    appkit_frame: NSRect,
    scale: f64,
}

struct Monitor {
    screen: Screen,
    quartz_bounds: CGRect,
    appkit_frame: NSRect,
    scale: f64,
    panel: Retained<OverlayPanel>,
    layer: Retained<CALayer>,
    buffer: Vec<u8>,
    dirty: bool,
    shown: bool,
}

impl Monitor {
    fn new(mtm: MainThreadMarker, desc: ScreenDesc) -> Self {
        let panel = OverlayPanel::new(mtm, desc.appkit_frame);
        let view = NSView::initWithFrame(
            mtm.alloc(),
            NSRect::new(
                objc2_foundation::NSPoint::new(0.0, 0.0),
                desc.appkit_frame.size,
            ),
        );
        view.setWantsLayer(true);
        let layer = view.layer().expect("layer-backed NSView");
        layer.setOpaque(false);
        layer.setContentsScale(desc.scale);
        panel.setContentView(Some(&view));
        Self {
            screen: desc.screen,
            quartz_bounds: desc.quartz_bounds,
            appkit_frame: desc.appkit_frame,
            scale: desc.scale,
            panel,
            layer,
            buffer: Vec::new(),
            dirty: false,
            shown: false,
        }
    }

    fn update_geometry(&mut self, desc: &ScreenDesc) {
        if self.quartz_bounds != desc.quartz_bounds
            || self.appkit_frame != desc.appkit_frame
            || (self.scale - desc.scale).abs() > f64::EPSILON
        {
            self.quartz_bounds = desc.quartz_bounds;
            self.appkit_frame = desc.appkit_frame;
            self.scale = desc.scale;
            self.panel.setFrame_display(desc.appkit_frame, false);
            self.layer.setContentsScale(desc.scale);
            self.dirty = true;
        }
    }

    fn hide(&mut self) {
        if self.shown {
            CATransaction::begin();
            CATransaction::setDisableActions(true);
            unsafe {
                self.layer.setContents(None);
            }
            CATransaction::commit();
            self.panel.orderOut(None);
            self.shown = false;
            self.buffer.clear();
            self.buffer.shrink_to_fit();
        }
        self.dirty = false;
    }

    fn render(&mut self, drawing: &Drawing, color_space: &CGColorSpace) {
        let width = self.quartz_bounds.size.width.round().max(1.0) as u32;
        let height = self.quartz_bounds.size.height.round().max(1.0) as u32;
        if let Some(image) = render_cg_image(
            &mut self.buffer,
            width,
            height,
            self.scale,
            drawing,
            self.screen,
            color_space,
        ) {
            CATransaction::begin();
            CATransaction::setDisableActions(true);
            let obj: &AnyObject = unsafe { &*(CFRetained::as_ptr(&image).as_ptr().cast()) };
            unsafe {
                self.layer.setContents(Some(obj));
            }
            CATransaction::commit();
        }
        if !self.shown {
            self.panel.orderFrontRegardless();
            self.shown = true;
        }
        self.dirty = false;
    }
}

fn render_cg_image(
    buffer: &mut Vec<u8>,
    width: u32,
    height: u32,
    scale: f64,
    drawing: &Drawing,
    screen: Screen,
    color_space: &CGColorSpace,
) -> Option<CFRetained<CGImage>> {
    let pixel_width = (width as f64 * scale).round().max(1.0) as u32;
    let pixel_height = (height as f64 * scale).round().max(1.0) as u32;
    let bytes_per_row = pixel_width as usize * 4;
    let byte_len = bytes_per_row * pixel_height as usize;

    if buffer.len() != byte_len {
        buffer.resize(byte_len, 0);
    } else {
        buffer.fill(0);
    }

    #[cfg(target_endian = "big")]
    compile_error!("demotool requires a little-endian macOS host");

    let mut pixels = PixmapMut::from_bytes(buffer, pixel_width, pixel_height)?;
    paint::render(
        &mut pixels,
        drawing,
        screen,
        Transform::from_scale(
            pixel_width as f32 / width as f32,
            pixel_height as f32 / height as f32,
        ),
    );

    let data = CFData::from_bytes(buffer);
    let provider = CGDataProvider::with_cf_data(Some(&data))?;
    let bitmap_info = CGBitmapInfo(
        CGImageByteOrderInfo::Order32Little.0 | CGImageAlphaInfo::PremultipliedFirst.0,
    );
    unsafe {
        CGImage::new(
            pixel_width as usize,
            pixel_height as usize,
            8,
            32,
            bytes_per_row,
            Some(color_space),
            bitmap_info,
            Some(&provider),
            ptr::null(),
            false,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.hide();
        self.panel.close();
    }
}

pub struct OverlayManager {
    monitors: Vec<Monitor>,
    color_space: CFRetained<CGColorSpace>,
}

impl OverlayManager {
    pub fn new(mtm: MainThreadMarker) -> Self {
        let color_space = CGColorSpace::new_device_rgb().expect("device RGB color space");
        let mut manager = Self {
            monitors: Vec::new(),
            color_space,
        };
        let _ = manager.sync_screens(mtm);
        manager
    }

    pub fn sync_screens(&mut self, mtm: MainThreadMarker) -> Vec<Screen> {
        let screens = current_screens(mtm);
        let active_ids: Vec<Screen> = screens.iter().map(|s| s.screen).collect();

        let removed: Vec<Screen> = self
            .monitors
            .iter()
            .map(|m| m.screen)
            .filter(|id| !active_ids.contains(id))
            .collect();
        self.monitors.retain(|m| active_ids.contains(&m.screen));

        for desc in screens {
            if let Some(mon) = self.monitors.iter_mut().find(|m| m.screen == desc.screen) {
                mon.update_geometry(&desc);
            } else {
                self.monitors.push(Monitor::new(mtm, desc));
            }
        }
        removed
    }

    pub fn mark_dirty(&mut self, dirty: DirtyScreens) {
        for mon in &mut self.monitors {
            mon.dirty |= dirty.includes(mon.screen);
        }
    }

    pub fn has_dirty(&self) -> bool {
        self.monitors.iter().any(|m| m.dirty)
    }

    pub fn locate(&self, global_quartz: CGPoint) -> Option<(Screen, Point)> {
        locate_point(
            self.monitors.iter().map(|m| {
                (
                    m.screen,
                    ScreenRect::new(
                        m.quartz_bounds.origin.x,
                        m.quartz_bounds.origin.y,
                        m.quartz_bounds.size.width,
                        m.quartz_bounds.size.height,
                    ),
                )
            }),
            global_quartz.x,
            global_quartz.y,
        )
    }

    pub fn flush(&mut self, session: &Session) {
        for mon in &mut self.monitors {
            if !session.screen_visible(mon.screen) {
                mon.hide();
                continue;
            }
            if !mon.shown || mon.dirty {
                mon.render(session.drawing(), &self.color_space);
            }
        }
    }

    pub fn hide_all(&mut self) {
        for mon in &mut self.monitors {
            mon.hide();
        }
    }
}

fn current_screens(mtm: MainThreadMarker) -> Vec<ScreenDesc> {
    let key = NSString::from_str("NSScreenNumber");
    let screens = NSScreen::screens(mtm);
    let mut result = Vec::with_capacity(screens.count());
    for i in 0..screens.count() {
        let screen = screens.objectAtIndex(i);
        let desc = screen.deviceDescription();
        let Some(value) = desc.objectForKey(&key) else {
            continue;
        };
        let Ok(number) = value.downcast::<NSNumber>() else {
            continue;
        };
        let display_id = number.unsignedIntValue() as CGDirectDisplayID;
        let quartz_bounds = CGDisplayBounds(display_id);
        let appkit_frame = screen.frame();
        let scale = screen.backingScaleFactor().max(1.0);
        result.push(ScreenDesc {
            screen: display_id,
            quartz_bounds,
            appkit_frame,
            scale,
        });
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_retina_bgra_cgimage_matching_paint_layout() {
        use demotool::core::drawing::{Brush, Color};

        let mut drawing = Drawing::default();
        drawing.start(Brush {
            color: Color::Orange,
            ..Brush::default()
        });
        drawing.enter(1, Point(16.0, 16.0));

        let color_space = CGColorSpace::new_device_rgb().unwrap();
        let mut buffer = Vec::new();
        let image = render_cg_image(&mut buffer, 32, 32, 2.0, &drawing, 1, &color_space)
            .expect("CGImage created");

        assert_eq!(CGImage::width(Some(&image)), 64);
        assert_eq!(CGImage::height(Some(&image)), 64);
        assert_eq!(
            CGImage::alpha_info(Some(&image)),
            CGImageAlphaInfo::PremultipliedFirst
        );
        assert_eq!(
            CGImage::byte_order_info(Some(&image)),
            CGImageByteOrderInfo::Order32Little
        );
        let [r, g, b] = Color::Orange.swatch().1;
        let offset = (32 * 64 + 32) * 4;
        assert_eq!(&buffer[offset..offset + 4], &[b, g, r, 255]);
    }
}
