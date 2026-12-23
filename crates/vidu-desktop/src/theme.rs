//! Dark cinematic color palette and layout metrics for Vidu Desktop.

#[derive(Debug, Clone, Copy)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn hex(val: u32) -> Self {
        Self {
            r: ((val >> 16) & 0xFF) as u8,
            g: ((val >> 8) & 0xFF) as u8,
            b: (val & 0xFF) as u8,
        }
    }

    pub const fn to_u32(self) -> u32 {
        ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }
}

pub const BG_VOID: Rgb = Rgb::hex(0x080A0F);
pub const BG_STAGE: Rgb = Rgb::hex(0x0C1018);
pub const BG_PANEL: Rgb = Rgb::hex(0x131823);
pub const BG_PANEL_ALT: Rgb = Rgb::hex(0x181F2D);
pub const BG_SURFACE_HOVER: Rgb = Rgb::hex(0x212B3F);
pub const BG_SURFACE_ACTIVE: Rgb = Rgb::hex(0x2A3650);
pub const BORDER_SUBTLE: Rgb = Rgb::hex(0x232B3B);
pub const BORDER_STRONG: Rgb = Rgb::hex(0x323F57);

pub const ACCENT_CYAN: Rgb = Rgb::hex(0x52D9E8);
pub const ACCENT_BLUE: Rgb = Rgb::hex(0x6D8BFF);
pub const ACCENT_VIOLET: Rgb = Rgb::hex(0xA78BFA);
pub const ACCENT_GREEN: Rgb = Rgb::hex(0x34D399);
pub const ACCENT_AMBER: Rgb = Rgb::hex(0xFBBF24);
pub const ACCENT_RED: Rgb = Rgb::hex(0xF87171);

pub const TEXT_PRIMARY: Rgb = Rgb::hex(0xF1F5F9);
pub const TEXT_SECONDARY: Rgb = Rgb::hex(0x9BA7B9);
pub const TEXT_MUTED: Rgb = Rgb::hex(0x64748B);

pub const HEADER_HEIGHT: f32 = 52.0;
pub const CONTROLS_HEIGHT: f32 = 104.0;
pub const DRAWER_WIDTH: f32 = 300.0;
