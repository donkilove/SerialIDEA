//! sRGB palette shared by the workbench, the terminal and the plotter.
use rune::{Color, TextStyle};
use serialidea_core::highlight::HighlightColor;

pub const BG: u32 = 0x181a1f;
pub const SURFACE: u32 = 0x23262d;
pub const HEADER: u32 = 0x282c34;
pub const INPUT: u32 = 0x1b1e24;
pub const BORDER: u32 = 0x3c414d;
pub const HOVER: u32 = 0x343a46;
pub const TEXT: u32 = 0xeff2f7;
pub const SOFT: u32 = 0xc2c9d6;
pub const MUTED: u32 = 0x98a3b6;
pub const BLUE: u32 = 0x528dff;
pub const ACCENT: u32 = 0x90b7ff;
pub const ACTIVE: u32 = 0x2e476e;
pub const GREEN: u32 = 0x65dabc;
pub const YELLOW: u32 = 0xf6bd71;
pub const RED: u32 = 0xff8c96;
pub const PURPLE: u32 = 0xc59cff;
pub const TRACES: [u32; 6] = [0x65dabc, 0x73a9ff, 0xffb568, 0xc69dff, 0xff879f, 0xcfe37c];
pub const BODY: TextStyle = TextStyle::new(13., 450.);
pub const SMALL: TextStyle = TextStyle::new(12., 450.);
pub const TITLE: TextStyle = TextStyle::new(13., 620.);
pub const MONO: TextStyle = TextStyle::new(13., 450.).mono();
pub const CODE: TextStyle = TextStyle::new(12., 450.).mono();

pub fn c(hex: u32) -> Color {
    Color::srgb(hex)
}
pub fn highlight(clr: HighlightColor) -> u32 {
    match clr {
        HighlightColor::Red => RED,
        HighlightColor::Green => GREEN,
        HighlightColor::Amber => YELLOW,
        HighlightColor::Blue => ACCENT,
        HighlightColor::Purple => PURPLE,
    }
}
