//! Midnight (RC-130-109): deep blue greys with a turquoise accent. One of the designs
//! rCubes offers its programs: the window, the text, the accent and the cursor are its colours, the
//! others are mixed from them. Every text reads at 4.5:1 on every fill of a list row.

use super::Palette;

pub(in crate::theme) const LIGHT: Palette = Palette {
    dark: false,
    window: 0xF7F9FF,
    surface: 0xE2E8FC,
    header: 0xDBE2FA,
    stroke: 0xCBD5F5,
    text: 0x2C3A72,
    text_secondary: 0x465591,
    accent: 0x135D5C,
    cursor: 0xC9DADE,
    cursor_inactive: 0xD6DEF8,
    selected: 0xE0E9EF,
    cursor_text: 0x0C1231,
    marked: 0xAB2B26,
    list_fill: 0xF7F9FF,
    list_text: 0x2C3A72,
    list_text_secondary: 0x465591,
    stripe: 0xEEF1FE,
    control: 0xDCE3FA,
    syntax: [
        0x1C55B0, 0x146478, 0x2D6A35, 0x8F4A0C, 0x7A3A9C, 0x465591, 0x465591, 0x2C3A72, 0x0D6A62,
        0x5A45B5, 0xB3222F,
    ],
    terminal: [
        0x2C3A72, 0xF7F9FF, 0x2C3A72, 0xB3222F, 0x2D6A35, 0x80590A, 0x1C55B0, 0x8A3595, 0x116A7A,
        0xAAB7E4, 0x606EA9, 0xCF3340, 0x35803F, 0x93680E, 0x2E6BD2, 0xA548B1, 0x187C8E, 0xFFFFFF,
    ],
};

pub(in crate::theme) const DARK: Palette = Palette {
    dark: true,
    window: 0x0C1231,
    surface: 0x18224C,
    header: 0x1E2957,
    stroke: 0x2C3A72,
    text: 0xD0D7F2,
    text_secondary: 0x98A4D3,
    accent: 0x20DED4,
    cursor: 0x103B52,
    cursor_inactive: 0x243062,
    selected: 0x0F334B,
    cursor_text: 0xF4F6FF,
    marked: 0xFFB900,
    list_fill: 0x0C1231,
    list_text: 0xD0D7F2,
    list_text_secondary: 0x98A4D3,
    stripe: 0x11193D,
    control: 0x1D2856,
    syntax: [
        0x8DB9F7, 0x7CCBDC, 0x9CCF94, 0xF0B27C, 0xD0A8EC, 0x98A4D3, 0x98A4D3, 0xD0D7F2, 0x76D0BC,
        0xB7B5FA, 0xFA9A9C,
    ],
    terminal: [
        0xD0D7F2, 0x0C1231, 0x070B20, 0xF0888C, 0x86C47F, 0xDDB45E, 0x7FAEF2, 0xCB98E4, 0x68BFD0,
        0xD0D7F2, 0x7583B8, 0xFFA9AB, 0xA6DC9E, 0xF5D083, 0xA4C8FF, 0xE0B8F5, 0x90DBE9, 0xFFFFFF,
    ],
};
