//! The tabs over a page of a dialog (RC-100-20), after WinUI's pivot: a row of tab labels above
//! the page's content, rCubes' tabs in the look of [`cubes::bars::page_tabs`], over a 1-px
//! `stroke` line across the page. The row is one stop of the focus ring (`theme::focus`): the
//! arrows choose the tab before and after it, a click the tab clicked. Which tab is chosen is the
//! caller's; the strip only sends `on_select`. `docs/design.md`, Tabs.

use iced::{
    Element, Length,
    widget::{Space, column, container},
};
use rcubes::tabs::{Tab, Tabs};

use super::{Tokens, cubes, divider, focus};

/// The tabs `tabs` - each its value and its label - with `chosen` marked, as one stop of the
/// ring named `name`; a click on a tab or an arrow sends `on_select` with the tab chosen.
pub fn strip<'a, T, Message>(
    tabs: &[(T, &'static str)],
    chosen: T,
    name: &str,
    on_select: impl Fn(T) -> Message + 'a,
    tokens: &'static Tokens,
) -> Element<'a, Message>
where
    T: Copy + PartialEq + 'static,
    Message: Clone + 'a,
{
    let options: Vec<T> = tabs.iter().map(|(tab, _)| *tab).collect();
    let moves = focus::moves(&options, Some(&chosen), &on_select);
    let entries = tabs
        .iter()
        .map(|&(tab, title)| Tab::new(tab, title))
        .collect();
    // A strip wider than the page goes on in a second line; no label leaves the page.
    let row: Element<'a, Message> = Tabs::new(name, entries, chosen, on_select)
        .width(Length::Shrink)
        .look(cubes::bars::page_tabs(tokens))
        .into();
    let line =
        container(Space::new().width(Length::Fill).height(1.0)).style(move |_| divider(tokens));
    column![focus::Stop::pick(row, name, moves), line]
        .width(Length::Fill)
        .into()
}

#[cfg(test)]
#[path = "page_tabs_tests.rs"]
mod tests;
