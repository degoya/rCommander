//! Sand (RC-130-109): warm sand greys with a turquoise accent. One of the designs
//! rCubes offers its programs: the window, the text, the accent and the cursor are its colours, the
//! others are mixed from them. Every text reads at 4.5:1 on every fill of a list row.

use super::Palette;

pub(in crate::theme) const LIGHT: Palette = Palette {
    dark: false,
    window: 0xFCF8EF,
    surface: 0xF1E7D3,
    header: 0xECE1CA,
    stroke: 0xE2D3B6,
    text: 0x463823,
    text_secondary: 0x5B4A32,
    accent: 0x135D5C,
    cursor: 0xCDD9D2,
    cursor_inactive: 0xE8DCC4,
    selected: 0xE5E8E0,
    cursor_text: 0x231B11,
    marked: 0xAB2B26,
    list_fill: 0xFCF8EF,
    list_text: 0x463823,
    list_text_secondary: 0x5B4A32,
    stripe: 0xF7F0E2,
    control: 0xEDE2CC,
    syntax: [
        0x1C55B0, 0x146478, 0x2D6A35, 0x8F4A0C, 0x7A3A9C, 0x5B4A32, 0x5B4A32, 0x463823, 0x0D6A62,
        0x5A45B5, 0xB3222F,
    ],
    terminal: [
        0x463823, 0xFCF8EF, 0x463823, 0xB3222F, 0x2D6A35, 0x80590A, 0x1C55B0, 0x8A3595, 0x116A7A,
        0xCDB992, 0x7D6A4A, 0xCF3340, 0x347D3E, 0x93680E, 0x2E6BD2, 0xA548B1, 0x177A8B, 0xFFFFFF,
    ],
};

pub(in crate::theme) const DARK: Palette = Palette {
    dark: true,
    window: 0x221A11,
    surface: 0x2C2318,
    header: 0x342A1D,
    stroke: 0x48392A,
    text: 0xE2D3B6,
    text_secondary: 0xB9A47F,
    accent: 0x20DED4,
    cursor: 0x224138,
    cursor_inactive: 0x3E3124,
    selected: 0x223930,
    cursor_text: 0xF7F0E2,
    marked: 0xFFB900,
    list_fill: 0x221A11,
    list_text: 0xE2D3B6,
    list_text_secondary: 0xB9A47F,
    stripe: 0x261E14,
    control: 0x33281C,
    syntax: [
        0x8DB9F7, 0x7CCBDC, 0x9CCF94, 0xF0B27C, 0xD0A8EC, 0xB8A27C, 0xB8A27C, 0xE2D3B6, 0x76D0BC,
        0xB7B5FA, 0xFA9A9C,
    ],
    terminal: [
        0xE2D3B6, 0x221A11, 0x150F08, 0xF0888C, 0x86C47F, 0xDDB45E, 0x7FAEF2, 0xCB98E4, 0x68BFD0,
        0xE2D3B6, 0x958261, 0xFFA9AB, 0xA6DC9E, 0xF5D083, 0xA4C8FF, 0xE0B8F5, 0x90DBE9, 0xFFFFFF,
    ],
};
