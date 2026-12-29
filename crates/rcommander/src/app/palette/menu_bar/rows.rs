//! The lines of the drawn bar's open menu (RC-130-102): the menu's items, and those of a submenu
//! under its title while it is open. It opens in place and closes the one beside it, so the card
//! stays inside a narrow window and at the largest text.
//!
//! A line is named by its number: every item of the menu counted from the top, the items of
//! closed submenus too. So the cursor stays on its line while a submenu opens or closes.

use crate::platform::menu_bar::BarItem;

/// A line of an open menu.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line<'a> {
    pub number: usize,
    /// How many submenus it lies in.
    pub depth: usize,
    /// The submenu it lies in, by its number.
    pub parent: Option<usize>,
    /// A submenu whose items are shown.
    pub open: bool,
    pub item: &'a BarItem,
}

impl Line<'_> {
    /// Whether the keys and the pointer stop at it: not at a separator, nor at a title without
    /// items - an empty submenu, an entry greyed out.
    pub fn stops(&self) -> bool {
        match self.item {
            BarItem::Entry { .. } => true,
            BarItem::Submenu { items, .. } => !items.is_empty(),
            BarItem::Separator => false,
        }
    }
}

/// The lines of a menu of `items` while the submenu `opened` and those round it are open.
pub fn lines(items: &[BarItem], opened: Option<usize>) -> Vec<Line<'_>> {
    let mut all = Vec::new();
    count(items, 0, None, &mut all);
    let mut open = Vec::new();
    let mut next = opened;
    while let Some(number) = next {
        open.push(number);
        next = all.get(number).and_then(|line| line.parent);
    }
    all.retain(|line| line.parent.is_none_or(|parent| open.contains(&parent)));
    for line in &mut all {
        line.open = open.contains(&line.number);
    }
    all
}

fn count<'a>(items: &'a [BarItem], depth: usize, parent: Option<usize>, all: &mut Vec<Line<'a>>) {
    for item in items {
        let number = all.len();
        all.push(Line {
            number,
            depth,
            parent,
            open: false,
            item,
        });
        if let BarItem::Submenu { items, .. } = item {
            count(items, depth + 1, Some(number), all);
        }
    }
}

#[cfg(test)]
#[path = "rows_tests.rs"]
mod tests;
