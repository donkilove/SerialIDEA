//! Small monochrome vector symbols, expressed in Rune's 24-point icon space.
use rune::Icon;
pub use rune_kit::glyphs::{CHECK, CHEVRON_DOWN, CLOCK, CLOSE, COPY, FOLDER, PLUS, SEARCH};

macro_rules! symbol {
    ($name:ident,$path:literal) => {
        pub static $name:Icon=Icon{
            name:concat!("si-",stringify!($name)),view:24.,
            body:concat!(r#"<path d=""#,$path,r#"" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round"/>"#),
        };
    };
}
symbol!(PORT, "M8 3v5m8-5v5M5 8h14v3a7 7 0 0 1-14 0zM12 18v3M3 8h18");
symbol!(CMD, "M5 4h14v16H5zM9 9l3 3-3 3m5 0h2");
symbol!(FILE, "M4 18v3h16v-3M12 16V3m-5 5 5-5 5 5");
symbol!(REPLY, "M4 11h11a5 5 0 0 1 5 5v3M9 6l-5 5 5 5M14 4h6m-4 3h4");
symbol!(STEPS, "M8 5h13M8 12h13M8 19h13M3 5h1m-1 7h1m-1 7h1");
symbol!(WAVE, "M2 12h5l3-9 4 18 3-9h5");
symbol!(COMPOSE, "M3 4h18v16H3zM3 14h18M6 17h4");
symbol!(
    FRAME,
    "M3 8V4h4M17 4h4v4M21 16v4h-4M7 20H3v-4M7 10v4m4-4h3v4h-3zM18 10v4"
);
symbol!(PEN, "M4 16 16 4l4 4L8 20H4zM13 7l4 4");
symbol!(CLEAR, "M3 6h18m-12 0V3h6v3M6 6l1 15h10l1-15m-8 4v7m4-7v7");
symbol!(
    REFRESH,
    "M20 10a8 8 0 0 0-14-4L3 9m0-6v6h6m-5 5a8 8 0 0 0 14 4l3-3m0 6v-6h-6"
);
symbol!(SEND, "M3 4l18 8-18 8 3-8zM6 12h15");
symbol!(FOLLOW, "M12 3v13M7 11l5 5 5-5M5 20h14");
symbol!(PAUSE, "M8 5v14m8-14v14");
symbol!(PLAY, "M6 4v16l13-8z");
symbol!(STOP, "M5 5h14v14H5z");
symbol!(SAVE, "M4 3h12l4 4v14H4zM8 3v6h7V3M8 21v-7h8v7");
symbol!(MORE, "M4 7h7m4 0h5m-9-3v6m-7 7h11m0-3v6m0-3h5");
symbol!(
    ZOOM,
    "M17 17l4 4M18 10.5a7.5 7.5 0 1 0-15 0 7.5 7.5 0 0 0 15 0M7 10.5h7m-3.5-3.5v7"
);
symbol!(MINUS, "M5 12h14");
