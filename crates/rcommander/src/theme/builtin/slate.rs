//! Slate (RC-120-67): rCommander's own palette, taken from no other scheme - slate greys of one
//! blue-grey hue and one blue. The dark mode puts mid-grey lists on a darker window, the light
//! mode white lists on pale grey; the cursor row is a strong blue, the selection a quieter one.
//! Names, marks and the accent read at 4.5:1 on every fill of a list row.

use super::Palette;

pub(in crate::theme) const LIGHT: Palette = Palette {
    dark: false,
    window: 0xE3E7EC,
    surface: 0xFAFBFC,
    header: 0xEDF0F4,
    stroke: 0xC3CAD4,
    text: 0x20272F,
    text_secondary: 0x434E5C,
    accent: 0x0F4191,
    cursor: 0x96C1FC,
    cursor_inactive: 0xD2D8E0,
    selected: 0xD9E8FD,
    cursor_text: 0x141A21,
    marked: 0x8B1239,
    list_fill: 0xFFFFFF,
    list_text: 0x20272F,
    list_text_secondary: 0x434E5C,
    stripe: 0xF3F5F8,
    control: 0xF1F3F6,
    syntax: [
        0x1C55B0, 0x146478, 0x2D6A35, 0x8F4A0C, 0x7A3A9C, 0x5C6776, 0x434E5C, 0x343F4C, 0x0D6A62,
        0x5A45B5, 0xB3222F,
    ],
    terminal: [
        0x20272F, 0xFAFBFC, 0x20272F, 0xB3222F, 0x2D6A35, 0x80590A, 0x1C55B0, 0x8A3595, 0x116A7A,
        0xC6CDD6, 0x5C6776, 0xCF3340, 0x35803F, 0x966A0E, 0x2E6BD2, 0xA548B1, 0x187F91, 0xFFFFFF,
    ],
};

pub(in crate::theme) const DARK: Palette = Palette {
    dark: true,
    window: 0x1F242A,
    surface: 0x2B323B,
    header: 0x323A44,
    stroke: 0x4D5866,
    text: 0xE9EDF2,
    text_secondary: 0xCAD2DD,
    accent: 0xB2D2FF,
    cursor: 0x1650B0,
    cursor_inactive: 0x4C5867,
    selected: 0x365583,
    cursor_text: 0xFFFFFF,
    marked: 0xFFD58F,
    list_fill: 0x3A434F,
    list_text: 0xF0F3F7,
    list_text_secondary: 0xCDD5DF,
    stripe: 0x404A57,
    control: 0x39424D,
    syntax: [
        0x8DB9F7, 0x7CCBDC, 0x9CCF94, 0xF0B27C, 0xD0A8EC, 0x9BA7B6, 0xC3CBD6, 0xD6DDE6, 0x76D0BC,
        0xB7B5FA, 0xFA9A9C,
    ],
    terminal: [
        0xE0E5EB, 0x2B323B, 0x171B20, 0xF0888C, 0x86C47F, 0xDDB45E, 0x7FAEF2, 0xCB98E4, 0x68BFD0,
        0xCBD2DB, 0x93A0B0, 0xFFA9AB, 0xA6DC9E, 0xF5D083, 0xA4C8FF, 0xE0B8F5, 0x90DBE9, 0xFFFFFF,
    ],
};
