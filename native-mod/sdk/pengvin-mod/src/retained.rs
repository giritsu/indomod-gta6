use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::overlay::Overlay;

mod image;
pub use image::{JpegRead, dimensions, file_dimensions};

const MAX_COMMANDS_PER_TICK: usize = 4096;
const MAX_TEXT_BYTES: usize = 1024;
pub const MAX_PATH_BYTES: usize = 1024;
pub const MAX_TEXTURES: usize = 256;

#[derive(Clone, Copy)]
pub enum Coordinates {
    Pixels,
    Viewport,
}

enum Command {
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rgba: u32,
    },
    Line {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        thickness: f32,
        rgba: u32,
    },
    Circle {
        cx: f32,
        cy: f32,
        r: f32,
        rgba: u32,
    },
    Text {
        x: f32,
        y: f32,
        scale: f32,
        rgba: u32,
        align: i32,
        text: Box<str>,
    },
    Image {
        id: i32,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tint: [f32; 4],
        additive: bool,
    },
}

#[derive(Default)]
struct Commands {
    staging: Vec<Command>,
    committed: Option<Arc<Vec<Command>>>,
}

#[derive(Default)]
pub struct Drawing {
    has_committed: AtomicBool,
    commands: Mutex<Commands>,
}

impl Drawing {
    pub const fn new() -> Self {
        Self {
            has_committed: AtomicBool::new(false),
            commands: Mutex::new(Commands {
                staging: Vec::new(),
                committed: None,
            }),
        }
    }

    fn commands(&self) -> MutexGuard<'_, Commands> {
        self.commands.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn push(&self, cmd: Command) {
        let mut cmds = self.commands();
        if cmds.staging.len() < MAX_COMMANDS_PER_TICK {
            cmds.staging.push(cmd);
        }
    }

    pub fn begin_tick(&self) {
        self.commands().staging.clear();
    }

    pub fn commit_tick(&self) {
        let mut cmds = self.commands();
        let old = cmds.committed.take().and_then(Arc::into_inner);
        if !cmds.staging.is_empty() {
            let mut staging = old.unwrap_or_default();
            staging.clear();
            let list = std::mem::replace(&mut cmds.staging, staging);
            cmds.committed = Some(Arc::new(list));
        }
        self.has_committed
            .store(cmds.committed.is_some(), Ordering::Release);
    }

    pub fn has_content(&self) -> bool {
        self.has_committed.load(Ordering::Acquire)
    }

    pub fn clear(&self) {
        let mut cmds = self.commands();
        *cmds = Commands::default();
        self.has_committed.store(false, Ordering::Release);
    }

    pub fn rect(&self, x: f32, y: f32, w: f32, h: f32, rgba: u32) {
        if rgba & 0xFF != 0 && finite(&[x, y, w, h]) && w > 0.0 && h > 0.0 {
            self.push(Command::Rect { x, y, w, h, rgba });
        }
    }

    pub fn line(&self, x0: f32, y0: f32, x1: f32, y1: f32, thickness: f32, rgba: u32) {
        if rgba & 0xFF != 0 && finite(&[x0, y0, x1, y1, thickness]) && thickness > 0.0 {
            self.push(Command::Line {
                x0,
                y0,
                x1,
                y1,
                thickness,
                rgba,
            });
        }
    }

    pub fn circle(&self, cx: f32, cy: f32, r: f32, rgba: u32) {
        if rgba & 0xFF != 0 && finite(&[cx, cy, r]) && r > 0.0 {
            self.push(Command::Circle { cx, cy, r, rgba });
        }
    }

    pub fn text(&self, text: &str, x: f32, y: f32, scale: f32, rgba: u32, align: i32) {
        let text = truncate_utf8(text, MAX_TEXT_BYTES);
        if rgba & 0xFF == 0 || text.is_empty() || !finite(&[x, y, scale]) || scale <= 0.0 {
            return;
        }
        let align = if matches!(align, 1 | 2) { align } else { 0 };
        self.push(Command::Text {
            x,
            y,
            scale,
            rgba,
            align,
            text: text.into(),
        });
    }

    pub fn draw_image(&self, id: i32, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
        if id > 0 && finite(&[x, y, w, h, alpha]) && w > 0.0 && alpha > 0.0 {
            let tint = [1.0, 1.0, 1.0, alpha.min(1.0)];
            self.push(Command::Image {
                id,
                x,
                y,
                w,
                h,
                tint,
                additive: false,
            });
        }
    }

    /// RGB bytes map onto an overdrive of `0.0..=2.0`, alpha onto `0.0..=1.0`.
    pub fn draw_image_add(&self, id: i32, x: f32, y: f32, w: f32, h: f32, rgba: u32) {
        if id > 0 && rgba & 0xFF != 0 && finite(&[x, y, w, h]) && w > 0.0 {
            let [r, g, b, a] = unpack_rgba(rgba);
            let tint = [r * 2.0, g * 2.0, b * 2.0, a];
            self.push(Command::Image {
                id,
                x,
                y,
                w,
                h,
                tint,
                additive: true,
            });
        }
    }

    pub fn render(
        &self,
        surface: &Overlay,
        coords: Coordinates,
        mut image: impl FnMut(i32, [f32; 4], [f32; 4], bool),
    ) {
        if !self.has_content() {
            return;
        }
        let normalized = matches!(coords, Coordinates::Viewport);
        let (vw, vh) = if normalized {
            let (w, h) = (surface.width, surface.height);
            if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
                return;
            }
            (w, h)
        } else {
            (1.0, 1.0)
        };
        let Some(list) = self.commands().committed.clone() else {
            return;
        };
        let mut scales: Vec<(f32, f32)> = Vec::new();
        for cmd in list.iter() {
            match *cmd {
                Command::Rect { x, y, w, h, rgba } => {
                    surface.rect(x * vw, y * vh, w * vw, h * vh, unpack_rgba(rgba), 0.0);
                }
                Command::Line {
                    x0,
                    y0,
                    x1,
                    y1,
                    thickness,
                    rgba,
                } => {
                    let thickness = if normalized {
                        (thickness * vh).clamp(1.0, 64.0)
                    } else {
                        thickness
                    };
                    surface.line(
                        x0 * vw,
                        y0 * vh,
                        x1 * vw,
                        y1 * vh,
                        unpack_rgba(rgba),
                        thickness,
                    );
                }
                Command::Circle { cx, cy, r, rgba } => {
                    surface.circle(cx * vw, cy * vh, r * vh, unpack_rgba(rgba), 0.0);
                }
                Command::Text {
                    x,
                    y,
                    scale,
                    rgba,
                    align,
                    ref text,
                } => {
                    let scale = if normalized {
                        scales
                            .iter()
                            .find(|&&(size, _)| size == scale)
                            .map(|&(_, s)| s)
                            .unwrap_or_else(|| {
                                let s = surface.text_scale(scale);
                                scales.push((scale, s));
                                s
                            })
                    } else {
                        scale
                    };
                    surface.text(x * vw, y * vh, text, scale, unpack_rgba(rgba), align);
                }
                Command::Image {
                    id,
                    x,
                    y,
                    w,
                    h,
                    tint,
                    additive,
                } => image(id, [x * vw, y * vh, w * vw, h * vh], tint, additive),
            }
        }
    }
}

fn finite(values: &[f32]) -> bool {
    values.iter().all(|v| v.is_finite())
}

pub fn unpack_rgba(rgba: u32) -> [f32; 4] {
    rgba.to_be_bytes().map(|b| f32::from(b) / 255.0)
}

fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}
