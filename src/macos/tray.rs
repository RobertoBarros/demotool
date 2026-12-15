use objc2::{AnyThread, MainThreadMarker, rc::Retained, runtime::AnyObject, sel};
use objc2_app_kit::{
    NSControlStateValueOff, NSControlStateValueOn, NSImage, NSMenu, NSMenuItem, NSStatusBar,
    NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{NSData, NSSize, NSString};
use tiny_skia::{Pixmap, Transform};

use crate::{
    drawing::{Brush, BrushSize, Color, Point},
    paint,
    settings::Settings,
};

pub struct TrayMenu {
    _status_item: Retained<NSStatusItem>,
    accessibility_item: Retained<NSMenuItem>,
    accessibility_separator: Retained<NSMenuItem>,
    color_items: Vec<Retained<NSMenuItem>>,
    size_items: Vec<Retained<NSMenuItem>>,
    autostart_item: Retained<NSMenuItem>,
}

impl TrayMenu {
    pub fn new(
        mtm: MainThreadMarker,
        target: &AnyObject,
        settings: Settings,
        needs_accessibility: bool,
    ) -> Self {
        let status_item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        status_item.setAutosaveName(Some(&NSString::from_str("demotool")));
        status_item.setVisible(true);
        if let Some(button) = status_item.button(mtm) {
            if let Some(icon) = render_status_icon() {
                button.setImage(Some(&icon));
            }
            button.setToolTip(Some(&NSString::from_str("demotool")));
        }

        let menu = NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str("demotool"));

        let accessibility_item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &NSString::from_str("Permitir Acessibilidade..."),
                Some(sel!(openAccessibility:)),
                &NSString::from_str(""),
            )
        };
        unsafe {
            accessibility_item.setTarget(Some(target));
        }
        accessibility_item.setHidden(!needs_accessibility);
        menu.addItem(&accessibility_item);

        let accessibility_separator = NSMenuItem::separatorItem(mtm);
        accessibility_separator.setHidden(!needs_accessibility);
        menu.addItem(&accessibility_separator);

        let color_parent = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &NSString::from_str("Cor do pincel"),
                None,
                &NSString::from_str(""),
            )
        };
        let color_menu = NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str("Cor do pincel"));
        let mut color_items = Vec::with_capacity(Color::ALL.len());
        for (index, &color) in Color::ALL.iter().enumerate() {
            let item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    mtm.alloc(),
                    &NSString::from_str(color.swatch().0),
                    Some(sel!(selectColor:)),
                    &NSString::from_str(""),
                )
            };
            unsafe {
                item.setTarget(Some(target));
            }
            item.setTag(index as isize);
            if let Some(swatch) = render_swatch_icon(color) {
                item.setImage(Some(&swatch));
            }
            color_menu.addItem(&item);
            color_items.push(item);
        }
        color_parent.setSubmenu(Some(&color_menu));
        menu.addItem(&color_parent);

        let size_parent = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &NSString::from_str("Espessura do pincel"),
                None,
                &NSString::from_str(""),
            )
        };
        let size_menu =
            NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str("Espessura do pincel"));
        let mut size_items = Vec::with_capacity(BrushSize::ALL.len());
        for (index, &size) in BrushSize::ALL.iter().enumerate() {
            let label = format!("{} px", size.width());
            let item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    mtm.alloc(),
                    &NSString::from_str(&label),
                    Some(sel!(selectBrushSize:)),
                    &NSString::from_str(""),
                )
            };
            unsafe {
                item.setTarget(Some(target));
            }
            item.setTag(index as isize);
            size_menu.addItem(&item);
            size_items.push(item);
        }
        size_parent.setSubmenu(Some(&size_menu));
        menu.addItem(&size_parent);

        let autostart_item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &NSString::from_str("Iniciar automaticamente"),
                Some(sel!(toggleAutostart:)),
                &NSString::from_str(""),
            )
        };
        unsafe {
            autostart_item.setTarget(Some(target));
        }
        menu.addItem(&autostart_item);

        menu.addItem(&NSMenuItem::separatorItem(mtm));

        let quit_item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &NSString::from_str("Encerrar"),
                Some(sel!(quitApp:)),
                &NSString::from_str(""),
            )
        };
        unsafe {
            quit_item.setTarget(Some(target));
        }
        menu.addItem(&quit_item);

        status_item.setMenu(Some(&menu));

        let tray = Self {
            _status_item: status_item,
            accessibility_item,
            accessibility_separator,
            color_items,
            size_items,
            autostart_item,
        };
        tray.apply_settings(settings);
        tray
    }

    pub fn apply_settings(&self, settings: Settings) {
        for (index, item) in self.color_items.iter().enumerate() {
            let state = if Color::ALL[index] == settings.brush.color {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            };
            item.setState(state);
        }
        for (index, item) in self.size_items.iter().enumerate() {
            let state = if BrushSize::ALL[index] == settings.brush.size {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            };
            item.setState(state);
        }
        self.autostart_item.setState(if settings.autostart {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
    }

    pub fn set_needs_accessibility(&self, needed: bool) {
        self.accessibility_item.setHidden(!needed);
        self.accessibility_separator.setHidden(!needed);
    }
}

fn png_to_image(png: &[u8], point_size: f64) -> Option<Retained<NSImage>> {
    let data = NSData::with_bytes(png);
    let image = NSImage::initWithData(NSImage::alloc(), &data)?;
    image.setSize(NSSize::new(point_size, point_size));
    image.setTemplate(false);
    Some(image)
}

fn render_status_icon() -> Option<Retained<NSImage>> {
    let mut pixmap = Pixmap::new(32, 32)?;
    paint::dot(
        &mut pixmap.as_mut(),
        Point(8.0, 8.0),
        Brush::default(),
        Transform::from_scale(2.0, 2.0),
        false,
    );
    let png = pixmap.encode_png().ok()?;
    png_to_image(&png, 16.0)
}

fn render_swatch_icon(color: Color) -> Option<Retained<NSImage>> {
    let mut pixmap = Pixmap::new(40, 40)?;
    paint::dot(
        &mut pixmap.as_mut(),
        Point(10.0, 10.0),
        Brush {
            color,
            ..Brush::default()
        },
        Transform::from_scale(2.0, 2.0),
        false,
    );
    let png = pixmap.encode_png().ok()?;
    png_to_image(&png, 16.0)
}
