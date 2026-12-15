use calloop::channel::Sender;
use ksni::{
    Icon, Tray,
    menu::{CheckmarkItem, MenuItem, RadioGroup, RadioItem, StandardItem, SubMenu},
};

use demotool::core::{
    app::{APP_NAME, MenuCommand, menu},
    drawing::{BrushSize, Color},
    paint,
    settings::Settings,
};

pub struct DemoTray {
    settings: Settings,
    sender: Sender<MenuCommand>,
    swatches: Vec<RadioItem>,
    icon: Vec<u8>,
    layout_marker: bool,
}

impl DemoTray {
    pub fn new(settings: Settings, sender: Sender<MenuCommand>) -> Self {
        let swatches = Color::ALL
            .iter()
            .map(|&color| RadioItem {
                label: color.swatch().0.into(),
                icon_data: paint::swatch_icon(color, 20, 1.0)
                    .encode_png()
                    .unwrap_or_default(),
                ..RadioItem::default()
            })
            .collect();
        let icon = paint::status_icon()
            .pixels()
            .iter()
            .flat_map(|pixel| {
                let c = pixel.demultiply();
                [c.alpha(), c.red(), c.green(), c.blue()]
            })
            .collect();
        Self {
            settings,
            sender,
            swatches,
            icon,
            layout_marker: false,
        }
    }

    pub fn apply_settings(&mut self, settings: Settings) {
        if settings != self.settings {
            self.layout_marker = !self.layout_marker;
            self.settings = settings;
        }
    }
}

impl Tray for DemoTray {
    const MENU_ON_ACTIVATE: bool = true;

    fn id(&self) -> String {
        APP_NAME.into()
    }

    fn title(&self) -> String {
        APP_NAME.into()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        vec![Icon {
            width: 32,
            height: 32,
            data: self.icon.clone(),
        }]
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let selected = Color::ALL
            .iter()
            .position(|&color| color == self.settings.brush.color)
            .unwrap_or(0);
        let selected_size = BrushSize::ALL
            .iter()
            .position(|&size| size == self.settings.brush.size)
            .unwrap_or(0);
        let mut palette = vec![
            RadioGroup {
                selected,
                options: self.swatches.clone(),
                select: Box::new(|tray: &mut Self, index| {
                    let _ = tray.sender.send(MenuCommand::Color(Color::ALL[index]));
                }),
            }
            .into(),
        ];
        // Quickshell treats partial property updates as full snapshots and
        // clears the icons. An invisible item forces ksni to refresh the layout.
        if self.layout_marker {
            palette.push(
                StandardItem {
                    visible: false,
                    ..StandardItem::default()
                }
                .into(),
            );
        }
        vec![
            SubMenu {
                label: menu::BRUSH_COLOR.into(),
                submenu: palette,
                ..SubMenu::default()
            }
            .into(),
            SubMenu {
                label: menu::BRUSH_SIZE.into(),
                submenu: vec![
                    RadioGroup {
                        selected: selected_size,
                        options: BrushSize::ALL
                            .iter()
                            .map(|&size| RadioItem {
                                label: menu::brush_size_label(size),
                                ..RadioItem::default()
                            })
                            .collect(),
                        select: Box::new(|tray: &mut Self, index| {
                            let _ = tray
                                .sender
                                .send(MenuCommand::BrushSize(BrushSize::ALL[index]));
                        }),
                    }
                    .into(),
                ],
                ..SubMenu::default()
            }
            .into(),
            CheckmarkItem {
                label: menu::AUTOSTART.into(),
                checked: self.settings.autostart,
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.sender.send(MenuCommand::ToggleAutostart);
                }),
                ..CheckmarkItem::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: menu::QUIT.into(),
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.sender.send(MenuCommand::Quit);
                }),
                ..StandardItem::default()
            }
            .into(),
        ]
    }
}
