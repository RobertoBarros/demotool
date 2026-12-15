use objc2::{AnyThread, MainThreadMarker, rc::Retained, runtime::AnyObject, sel};
use objc2_app_kit::{
    NSControlStateValueOff, NSControlStateValueOn, NSImage, NSMenu, NSMenuItem, NSStatusBar,
    NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{NSData, NSSize, NSString};

use demotool::core::{
    app::{APP_NAME, menu},
    drawing::{BrushSize, Color},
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
        status_item.setAutosaveName(Some(&NSString::from_str(APP_NAME)));
        status_item.setVisible(true);
        if let Some(button) = status_item.button(mtm) {
            if let Some(icon) = render_status_icon() {
                button.setImage(Some(&icon));
            }
            button.setToolTip(Some(&NSString::from_str(APP_NAME)));
        }

        let menu_bar = NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str(APP_NAME));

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
        menu_bar.addItem(&accessibility_item);

        let accessibility_separator = NSMenuItem::separatorItem(mtm);
        accessibility_separator.setHidden(!needs_accessibility);
        menu_bar.addItem(&accessibility_separator);

        let color_parent = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &NSString::from_str(menu::BRUSH_COLOR),
                None,
                &NSString::from_str(""),
            )
        };
        let color_menu = NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str(menu::BRUSH_COLOR));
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
        menu_bar.addItem(&color_parent);

        let size_parent = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &NSString::from_str(menu::BRUSH_SIZE),
                None,
                &NSString::from_str(""),
            )
        };
        let size_menu = NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str(menu::BRUSH_SIZE));
        let mut size_items = Vec::with_capacity(BrushSize::ALL.len());
        for (index, &size) in BrushSize::ALL.iter().enumerate() {
            let label = menu::brush_size_label(size);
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
        menu_bar.addItem(&size_parent);

        let autostart_item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &NSString::from_str(menu::AUTOSTART),
                Some(sel!(toggleAutostart:)),
                &NSString::from_str(""),
            )
        };
        unsafe {
            autostart_item.setTarget(Some(target));
        }
        menu_bar.addItem(&autostart_item);

        menu_bar.addItem(&NSMenuItem::separatorItem(mtm));

        let quit_item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &NSString::from_str(menu::QUIT),
                Some(sel!(quitApp:)),
                &NSString::from_str(""),
            )
        };
        unsafe {
            quit_item.setTarget(Some(target));
        }
        menu_bar.addItem(&quit_item);

        status_item.setMenu(Some(&menu_bar));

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
    let png = paint::status_icon().encode_png().ok()?;
    png_to_image(&png, 16.0)
}

fn render_swatch_icon(color: Color) -> Option<Retained<NSImage>> {
    let png = paint::swatch_icon(color, 40, 2.0).encode_png().ok()?;
    png_to_image(&png, 16.0)
}
