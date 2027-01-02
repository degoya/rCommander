//! OLED black (RC-130-109): lists on pure black, or on white, without a tint, and a turquoise accent. One of the designs
//! rCubes offers its programs: the window, the text, the accent and the cursor are its colours, the
//! others are mixed from them. Every text reads at 4.5:1 on every fill of a list row.

use super::Palette;

pub(in crate::theme) const LIGHT: Palette = Palette {
    dark: false,
    window: 0xFFFFFF,
    surface: 0xF0F0F0,
    header: 0xEBEBEB,
    stroke: 0xDEDEDE,
    text: 0x303030,
    text_secondary: 0x565656,
    accent: 0x135D5C,
    cursor: 0xD0DFDE,
    cursor_inactive: 0xE6E6E6,
    selected: 0xE7EFEF,
    cursor_text: 0x000000,
    marked: 0xAE2C27,
    list_fill: 0xFFFFFF,
    list_text: 0x303030,
    list_text_secondary: 0x565656,
    stripe: 0xF8F8F8,
    control: 0xECECEC,
    syntax: [
        0x1C55B0, 0x146478, 0x2D6A35, 0x8F4A0C, 0x7A3A9C, 0x565656, 0x565656, 0x303030, 0x0D6A62,
        0x5A45B5, 0xB3222F,
    ],
    terminal: [
        0x303030, 0xFFFFFF, 0x303030, 0xB3222F, 0x2D6A35, 0x80590A, 0x1C55B0, 0x8A3595, 0x116A7A,
        0xC4C4C4, 0x757575, 0xCF3340, 0x35803F, 0x966A0E, 0x2E6BD2, 0xA548B1, 0x187F91, 0xFFFFFF,
    ],
};

pub(in crate::theme) const DARK: Palette = Palette {
    dark: true,
    window: 0x000000,
    surface: 0x181818,
    header: 0x1F1F1F,
    stroke: 0x303030,
    text: 0xDEDEDE,
    text_secondary: 0xA6A6A6,
    accent: 0x20DED4,
    cursor: 0x083835,
    cursor_inactive: 0x242424,
    selected: 0x052422,
    cursor_text: 0xFAFAFA,
    marked: 0xFFB900,
    list_fill: 0x000000,
    list_text: 0xDEDEDE,
    list_text_secondary: 0xA6A6A6,
    stripe: 0x0B0B0B,
    control: 0x1E1E1E,
    syntax: [
        0x8DB9F7, 0x7CCBDC, 0x9CCF94, 0xF0B27C, 0xD0A8EC, 0xA6A6A6, 0xA6A6A6, 0xDEDEDE, 0x76D0BC,
        0xB7B5FA, 0xFA9A9C,
    ],
    terminal: [
        0xDEDEDE, 0x000000, 0x000000, 0xF0888C, 0x86C47F, 0xDDB45E, 0x7FAEF2, 0xCB98E4, 0x68BFD0,
        0xDEDEDE, 0x7A7A7A, 0xFFA9AB, 0xA6DC9E, 0xF5D083, 0xA4C8FF, 0xE0B8F5, 0x90DBE9, 0xFFFFFF,
    ],
};
