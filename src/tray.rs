use calloop::channel::Sender;
use ksni::{
    Icon, Tray,
    menu::{CheckmarkItem, MenuItem, RadioGroup, RadioItem, StandardItem, SubMenu},
};
use tiny_skia::{Pixmap, Transform};

use crate::{
    drawing::{Brush, BrushSize, Color, Point},
    paint,
    settings::Settings,
};

pub enum Command {
    Color(Color),
    BrushSize(BrushSize),
    Autostart,
    Quit,
}

pub struct DemoTray {
    settings: Settings,
    sender: Sender<Command>,
    swatches: Vec<RadioItem>,
    icon: Vec<u8>,
    layout_marker: bool,
}

impl DemoTray {
    pub fn new(settings: Settings, sender: Sender<Command>) -> Self {
        let swatches = Color::ALL
            .iter()
            .map(|&color| {
                let mut pixmap = Pixmap::new(20, 20).expect("fixed icon size");
                paint::dot(
                    &mut pixmap.as_mut(),
                    Point(10.0, 10.0),
                    Brush {
                        color,
                        ..Brush::default()
                    },
                    Transform::identity(),
                    false,
                );
                RadioItem {
                    label: color.swatch().0.into(),
                    icon_data: pixmap.encode_png().unwrap_or_default(),
                    ..RadioItem::default()
                }
            })
            .collect();
        let mut pixmap = Pixmap::new(32, 32).expect("fixed icon size");
        paint::dot(
            &mut pixmap.as_mut(),
            Point(8.0, 8.0),
            Brush::default(),
            Transform::from_scale(2.0, 2.0),
            false,
        );
        let icon = pixmap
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
        "demotool".into()
    }

    fn title(&self) -> String {
        "demotool".into()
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
                    let _ = tray.sender.send(Command::Color(Color::ALL[index]));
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
                label: "Cor do pincel".into(),
                submenu: palette,
                ..SubMenu::default()
            }
            .into(),
            SubMenu {
                label: "Espessura do pincel".into(),
                submenu: vec![
                    RadioGroup {
                        selected: selected_size,
                        options: BrushSize::ALL
                            .iter()
                            .map(|size| RadioItem {
                                label: format!("{} px", size.width()),
                                ..RadioItem::default()
                            })
                            .collect(),
                        select: Box::new(|tray: &mut Self, index| {
                            let _ = tray.sender.send(Command::BrushSize(BrushSize::ALL[index]));
                        }),
                    }
                    .into(),
                ],
                ..SubMenu::default()
            }
            .into(),
            CheckmarkItem {
                label: "Iniciar automaticamente".into(),
                checked: self.settings.autostart,
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.sender.send(Command::Autostart);
                }),
                ..CheckmarkItem::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Encerrar".into(),
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.sender.send(Command::Quit);
                }),
                ..StandardItem::default()
            }
            .into(),
        ]
    }
}
