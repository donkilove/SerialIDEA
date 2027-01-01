//! Semantic sRGB tokens. Keep the u32 interface for packet spans and canvas strokes.
use rune::{Color, Cx, El, HelpLook, Provided, TextStyle, provided};
use serialidea_core::highlight::HighlightColor;

pub const BG: u32 = 0x15181e;
pub const SURFACE: u32 = 0x212630;
pub const HEADER: u32 = 0x262c37;
pub const INPUT: u32 = 0x191d25;
pub const BORDER: u32 = 0x3b4454;
pub const HOVER: u32 = 0x333c4b;
pub const TEXT: u32 = 0xf2f5fa;
pub const SOFT: u32 = 0xc8d0dd;
pub const MUTED: u32 = 0xa1aec2;
pub const BLUE: u32 = 0x679bff;
pub const ACCENT: u32 = 0x9ac1ff;
pub const ACTIVE: u32 = 0x253f67;
pub const ACTIVE_HOVER: u32 = 0x304e79;
pub const GREEN: u32 = 0x68dfbe;
pub const YELLOW: u32 = 0xffc477;
pub const RED: u32 = 0xff929f;
pub const PURPLE: u32 = 0xcea9ff;
pub const DANGER_BG: u32 = 0x452831;
pub const PRIMARY: u32 = 0x265fce;
pub const PRIMARY_HOVER: u32 = 0x306cda;
pub const PRIMARY_PRESS: u32 = 0x204faa;
pub const ON_PRIMARY: u32 = 0xffffff;
pub const TRACES: [u32; 6] = [GREEN, 0x80b5ff, 0xffb568, PURPLE, 0xff879f, 0xcfe37c];
pub const BODY: TextStyle = TextStyle::new(13., 450.);
pub const SMALL: TextStyle = TextStyle::new(12., 450.);
pub const TITLE: TextStyle = TextStyle::new(13., 620.);
pub const MONO: TextStyle = TextStyle::new(13., 450.).mono();
pub const CODE: TextStyle = TextStyle::new(12., 450.).mono();

// A stable provider identity keeps the memo cache hot across serial batches.
// Rune captures the scope when constructing deferred virtual rows.
struct Light;
thread_local! {
    static LIGHT: Provided<Light> = Provided::new(Light);
}

fn daylight(hex: u32) -> u32 {
    match hex {
        BG => 0xe9eef5,
        SURFACE => 0xffffff,
        HEADER => 0xf2f5fa,
        INPUT => 0xf8fafd,
        BORDER => 0xcbd4e2,
        HOVER => 0xe0e8f3,
        TEXT => 0x15233a,
        SOFT => 0x35445b,
        MUTED => 0x53637a,
        BLUE => 0x2460c2,
        ACCENT => 0x124da9,
        ACTIVE => 0xd8e8ff,
        ACTIVE_HOVER => 0xc6dcfc,
        GREEN => 0x00634e,
        YELLOW => 0x884700,
        RED => 0xac203a,
        PURPLE => 0x7134ac,
        DANGER_BG => 0xffe9eb,
        0x80b5ff => 0x1a58ac,
        0xffb568 => 0x984801,
        0xff879f => 0xb91a51,
        0xcfe37c => 0x506500,
        // Literal colours still used by terminal, plotter and ports.
        0x292932 => 0xfff6e8,
        0xffd5a0 => 0x743c02,
        0xd6deec => 0x20324e,
        0x3b3228 => 0xfff2da,
        0x343944 => 0xe0e5ef,
        0x573138 => 0xffe8ec,
        0x85434c => 0xeab2bc,
        other => other,
    }
}

pub fn c(hex: u32) -> Color {
    Color::srgb(if provided::<Light>().is_some() {
        daylight(hex)
    } else {
        hex
    })
}

pub fn themed<S>(light: bool, cx: &mut Cx<S>, build: impl FnOnce(&mut Cx<S>) -> El) -> El {
    let render = |cx: &mut Cx<S>| {
        cx.foreground(c(TEXT));
        cx.focus_ring(2., 0., c(BLUE));
        cx.help_look(
            HelpLook::system(!light)
                .fill(c(SURFACE))
                .ink(c(TEXT))
                .ring(1., c(BORDER))
                .font(SMALL)
                .radius(6.)
                .padding(9., 6.)
                .gap(6.)
                .max_width(Some(360.))
                .keycaps(c(HEADER), c(SOFT), CODE, false)
                .delay(0.45)
                .skip_delay(0.12)
                .on_focus(true),
        );
        build(cx)
    };
    if light {
        LIGHT.with(|theme| cx.provide(theme, render))
    } else {
        render(cx)
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(rgb: u32) -> f64 {
        let channel = |shift| {
            let s = f64::from((rgb >> shift) & 255u32) / 255.;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    }

    #[test]
    fn text_and_primary_actions_remain_legible_in_both_themes() {
        for light in [false, true] {
            let ratio = |fg, bg| {
                let l = |rgb| luminance(if light { daylight(rgb) } else { rgb }) + 0.05;
                let (a, b) = (l(fg), l(bg));
                a.max(b) / a.min(b)
            };
            for fg in [TEXT, SOFT, MUTED, ACCENT, GREEN, YELLOW, RED, PURPLE] {
                for bg in [BG, SURFACE, INPUT, HEADER] {
                    assert!(ratio(fg, bg) >= 4.5, "light={light}, {fg:x} on {bg:x}");
                }
            }
            for bg in [PRIMARY, PRIMARY_HOVER, PRIMARY_PRESS] {
                assert!(ratio(ON_PRIMARY, bg) >= 4.5);
            }
        }
    }
}
