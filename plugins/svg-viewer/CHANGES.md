# Changes

## 0.1.14

Its settings `size` and `background` have names in the settings, "Longest side in pixels" and
"Background", in every language rCommander speaks.

## 0.1.13

Rebuilt against plugin contract 0.10.0; no other change.

## 0.1.12

Rebuilt against plugin contract 0.9.0; no other change.

## 0.1.11

Rebuilt against plugin contract 0.8.0; no other change.

## 0.1.10

Rebuilt against plugin contract 0.7.0; no other change.

## 0.1.9

Draws with resvg 0.51: gradients and masks with `color-interpolation="linearRGB"`, `pathLength`
for dashes and text paths, and the size of a `<symbol>` show as the SVG specification asks;
filters are drawn by resvg's new filter engine, and the "too complex" check counts what it
plans for them. Text keeps the bundled font, now loaded without a font database.

## 0.1.8

Speaks German, French and Spanish: its name, description and error messages follow rCommander's
language instead of staying English. Built against plugin contract 0.6.0.

## 0.1.7

Draws with resvg 0.50. Three ways a small file could still keep the plugin busy end with "too
complex" again: a text path with its own path data instead of a link, a style sheet split by a
comment or an element, and a pattern inside a pattern whose outer tile is under one pixel. Built
against plugin contract 0.6.0.

## 0.1.6

A file the viewer refuses (too large, a damaged `.svgz`, not an SVG, too complex) shows its
explanation again: the failure codes carry the plugin's id, as its texts do. Built against plugin
contract 0.6.0.

## 0.1.5

Two more ways a small file kept the plugin busy end with "too complex" at once. An arc with a
huge radius, which the renderer would cut into hundreds of thousands of curves, is refused, and
so are arcs that together make more than a million curves; an ordinary arc makes a handful. And
the canvases the renderer draws groups with an opacity, a filter, a mask or a clip path into are
counted before anything is drawn: nested or repeated beyond 64 million pixels, the picture is
refused instead of running out of memory.

Built against plugin contract 0.4.0.

## 0.1.4

A DOCTYPE no longer expands entities: the usual `<!DOCTYPE svg PUBLIC ...>` line is ignored and
the picture draws, while a picture that uses an entity its DOCTYPE declares shows an error instead
of the picture. A few kilobytes of such entities could fill the plugin's memory before. The
nesting limit is checked once more on the parsed document, and the parser stops at the element
limit instead of building everything first.

## 0.1.3

The limit against SVG bombs counts what the renderer really builds. An SVG embedded as a `data:`
picture now counts against it each time it is drawn, an id defined twice is taken at its first
element, and a reference with spaces around `#id` is followed. Any of these let a small file make
the renderer build billions of elements before. Markers count once for every vertex they are
drawn on, patterns once for every shape painted with them, nested ones included, and the canvases
patterns are drawn into have a limit of their own; a ring of markers or patterns that refer to
each other is refused.

## 0.1.2

Drawn with resvg 0.49: an SVG that names its link both as `href` and `xlink:href` follows
`href`, as SVG 2 asks. An SVG embedded as a `data:` picture still draws no picture of its own.

## 0.1.1

Built against plugin contract 0.3.0; nothing else changed.

## 0.1.0

The first release: SVG and SVGZ drawn as a picture at 512, 1024 or 2048 pixels on a transparent,
white or black background, text in the bundled Lato font, and the source coloured as XML. Nothing
outside the file is loaded.
