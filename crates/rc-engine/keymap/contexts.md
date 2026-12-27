<!--
The keys inside dialogs, the viewer, the command line and the terminal: what their widgets
handle themselves, outside the keymap. scripts/keyboard-reference.sh puts this file into the
generated wiki page reference/keyboard-shortcuts.md; keep it in step with the code of the
dialog a change touches, then run the script. A heading keeps its words: other pages link to it.
-->
## Keys inside the window's parts

These keys work in one part of the window or in one dialog, while it has the keyboard. They are not in
**Settings > Keyboard > Shortcuts**.

### Command palette (Ctrl+Shift+P)

| Key | Action |
| --- | --- |
| Letters | Find an action by its name or its key, such as `ctrl+f3`; every word must match |
| Up, Down, PgUp, PgDn | Choose a row |
| Enter, click | Run it, as its key would |
| Esc | Close the palette |

### Quick search and command line

**Quick search** jumps to the first name that starts with the letters you type. `*` and `?` work too.

| Key | Action |
| --- | --- |
| Ctrl+Alt+letters | Start a quick search |
| Down | Next match |
| Up | Previous match |

Other keys to start it, and matching anywhere in a name: **Settings > Folders > Search and filters**.

**The command line** is under the panels.

| Key | Action |
| --- | --- |
| Letters | Type into the command line |
| Enter | Run the line in the active panel's folder |
| Shift+Enter | Run it and keep the console open |
| Up, Down | The previous command lines |
| Esc | Empty the command line, or lift the panel's filter |

### Prompts and popups

These keys work in every dialog:

| Key | Action |
| --- | --- |
| Tab | Next field, button, checkbox or list |
| Shift+Tab | The one before |
| Arrows, on a button | The next button; not in the questions of an AI assistant or a plugin |
| Alt+underlined letter | Press the button or checkbox with that letter, or go to the field or list it belongs to |
| The underlined letter alone | The same, while a button or checkbox has the keyboard |
| F10 | The same as Esc; without a dialog F10 quits |

The letters are underlined while you hold Alt. To see them always, turn on **Settings > Keyboard > Keys >
Always underline access keys**. What F10 does is set beside it, under **F10**.

These keys work in some places only:

| Key | Where | Action |
| --- | --- | --- |
| Up, Down | Selecting by mask (Num +, Num -) | The last 20 masks |
| Enter | Selecting by mask | Select |
| Esc | Selecting by mask | Close without selecting |
| Arrows, Home, End, Enter, Space, Esc | Folder history (Alt+Down), hotlist (Ctrl+D), drive menu (Alt+F1, Alt+F2) | Choose an entry, take it or close |
| A drive letter | Drive menu | Go to that drive |
| Esc | While folder sizes are counted | Stop counting |
| Enter | Settings | OK |

### Menus and lists

These keys work in the context menus, in the drive menu and in the lists of tabs and sessions.

| Key | Action |
| --- | --- |
| Shift+F10, Menu | Open the context menu of what is under the cursor |
| Up, Down, Home, End | Choose an entry |
| Enter, Space | Take it |
| Esc | Close the menu |
| A letter | Take the entry that starts with it; if there are several, go to the next one |

In the file list, the context menu is for the selection or the file under the cursor. In the drive menu
it is for the drive, in the list of tabs for the tab.

**Ctrl+Shift+A** lists all tabs of the panel, also those behind `»`. While the panel shows its terminal,
it lists the terminal's sessions, also from inside the terminal.

| Key in this list | Action |
| --- | --- |
| Del | Close the tab or session under the cursor |
| Ctrl+Up, Ctrl+Down | Move the tab one place to the left or right |

The drive menu lists every drive, also those behind the drive bar's `»`.

### Lister (F3) and Quick View (Ctrl+Q)

**Choose the view:**

| Key | Action |
| --- | --- |
| 1 | Text |
| 2 | Binary |
| 3 | Hex |
| 4 | Image |
| 5 | A Markdown file: preview or text |
| 7 | A document shown by a viewer plugin: its next view, such as coloured text or tree |
| W | Wrap lines, or not |
| T | Tab width 8, 4 or 2 |

**Choose the encoding of a text:**

| Key | Action |
| --- | --- |
| A | Windows-1252 |
| S | Code page 437 (DOS) |
| 6 | UTF-16 LE |
| 8 | UTF-8 |
| E | Next encoding |

**Move, search and copy:**

| Key | Action |
| --- | --- |
| Up, Down | Scroll by a line |
| PgUp, PgDn, Space | Scroll by a page; Space goes down |
| Home, End | Go to the start or the end |
| Left, Right | Scroll a text sideways when its lines are not wrapped |
| N | Next file: of the panel, or of the marked files you opened the viewer with |
| P | Previous file of the same |
| F2 | Read the file again |
| Shift+F | Follow the file: show new lines as it grows, or stop |
| F7, Ctrl+F | Search for text, with or without case, or for hex bytes |
| F3 | Find next |
| Shift+F3 | Find previous |
| Ctrl+G | Go to an offset |
| Ctrl+A | Select all, also in the Markdown preview |
| Ctrl+C | Copy the selected text, also in the Markdown preview |
| Esc | Stop a search, close a bar, close the viewer |

**Change the size:**

| Key | Action |
| --- | --- |
| Ctrl+`+`, Ctrl+Num +, Ctrl+`=` | Larger text, up to 72 pt; an image zooms in |
| Ctrl+`-`, Ctrl+Num - | Smaller text, down to 6 pt; an image zooms out |
| Ctrl+wheel | Larger or smaller |
| Ctrl+0 | Text back to the viewer font size; an image fits the window |
| Num +, `+`, `=` | Zoom an image in |
| Num -, `-` | Zoom an image out |
| F | Image fit to the window, or at 100 % |
| R | Turn the image right |
| Shift+R | Turn the image left |

**Move in a tree**, for example of a JSON file:

| Key | Action |
| --- | --- |
| Right | Unfold a node, or go to its first child |
| Left | Fold a node, or go to its parent |
| Up, Down, PgUp, PgDn, Home, End | Move through the rows |

### Connection manager (Ctrl+F)

In the tree:

| Key | Action |
| --- | --- |
| Up, Down, Home, End, PgUp, PgDn | Move |
| Right | Open a folder |
| Left | Close a folder, or go to the folder above |
| Letters | Type into the filter, which then has the keyboard |
| Enter | Open the server in the active panel, as files or a terminal (*Opens as*); open or close a folder |
| Shift+Enter | Open a terminal on the SSH server |
| Ctrl+Enter | Connect to the SSH server; the manager stays open |
| Insert | New connection |
| F7 | New folder |
| Shift+F5 | Duplicate the connection |
| F2 | Rename |
| F8, Del | Delete, after a question |
| Space | Show the connection or folder in the drive bar, or no longer |
| Ctrl+Up, Ctrl+Down | Move the entry up or down among its kind |
| Ctrl+Left | Move the entry out of its folder |
| Ctrl+Right | Move the entry into the folder above it |
| Ctrl+X, Ctrl+V | Cut and paste a connection or folder |
| Shift+F10, Menu | The menu of the tree: the toolbar's actions, new connection, new folder, duplicate |
| Tab | To the buttons under the tree, into the form and through its fields |
| Shift+Tab | To the filter |
| Esc | Close a question or the menu, otherwise the manager |

Keys that type nothing in the filter, such as Up and Down, still work the tree.

In the form:

| Key | Action |
| --- | --- |
| Tab, Shift+Tab | Next or previous field |
| Left | Previous value of a choice |
| Right, Space | Next value of a choice |
| Enter | Save |
| Esc | Close a question, otherwise the manager |

### Queue window (Ctrl+Shift+Q)

The keys act on the selected jobs. Without a selection they act on the job under the cursor.

| Key | Action |
| --- | --- |
| Up, Down | Move the cursor; the selection stays |
| Shift+Up, Shift+Down | Extend the selection |
| Space, Insert | Select or unselect the job and go to the next |
| Ctrl+A | Select all jobs of the list |
| Ctrl+Up, Ctrl+Down | Move waiting jobs up or down |
| Ctrl+Home, Ctrl+End | Move waiting jobs to the front or the end |
| P | Resume the paused jobs among them; if none is paused, pause them |
| Del | Take the jobs off the queue; asks first when one of them has started, and cancels it |
| Enter | Answer the question of the job under the cursor |
| Shift+F10, Menu | The queue's menu |
| Esc | Close the menu, otherwise the window; the jobs go on |

Two keys send a job there:

- **F2** in the copy or move dialog (F5, F6) puts the job into the queue.
- **F2** or **Esc** in a job's progress window sends the running job to the background.

### Multi-rename (Ctrl+M)

| Key | Action |
| --- | --- |
| Alt+N | Rename mask |
| Alt+X | Extension mask |
| Alt+S | Search for |
| Alt+R | Replace with |
| Alt+A | *^ Case* |
| Alt+1 | *1x* |
| Alt+E | *[E]* |
| Alt+G | *RegEx* |
| Alt+B | *Subst.* |
| Alt+C | Upper and lower case |
| Alt+T | Counter |
| Alt+D | *&lt;Default&gt;* |
| Alt+P | Preset name |
| F2 | Save the preset |
| Alt+L | Write a log |
| Ctrl+Up, Ctrl+Down | Move a file in the list |
| Alt+O | Sort by the old name |
| Tab, Shift+Tab | Through the fields |
| Enter | Start |
| Alt+U | Undo the last multi-rename |
| F5 | Next step: the new names become the old ones, the rule goes back to *&lt;Default&gt;* |
| Alt+M, Shift+F10 | *More...*: names from a file or the clipboard, edit names, next step |
| Esc, F10 | Close |

### Compare by content (Ctrl+Shift+F3) and synchronize (Alt+Shift+F2)

When you compare two files:

| Key | Action |
| --- | --- |
| Alt+Down | Next difference |
| Alt+Up | Previous difference |
| Up, Down, PgUp, PgDn, Home, End | Scroll; in the structure view, move in the list |
| Enter | In the structure view: show the change in the text |
| F6, Alt+M | Edit mode on or off |
| Ctrl+S | Save the changed files |
| Esc | Close; asks first when changes are not saved |

In the edit mode:

| Key | Action |
| --- | --- |
| Up, Down, PgUp, PgDn, Home, End | Move the cursor |
| Ctrl+Left | Work on the left file |
| Ctrl+Right | Work on the right file |
| Alt+Right | Copy the block of differences under the cursor to the right |
| Alt+Left | Copy it to the left |
| Enter | Change the line under the cursor; Enter again takes what you typed, Esc drops it |
| Insert | Add a new line |
| Del | Delete the line under the cursor |
| Ctrl+Z, Alt+Backspace | Undo |
| Ctrl+Y | Redo |

When you synchronize folders:

| Key | Action |
| --- | --- |
| Enter | Compare the folders |
| Up, Down, PgUp, PgDn, Home, End | Move in the list |
| Space, click | Change the action of a row |
| F3, double click | Compare a pair of files by content |
| Esc | Stop a running comparison, then close |

### Terminal (only in rCommander)

Every key goes to the shell, except the keys in this table and these four:

- the key that switches between file list and terminal: Ctrl+Ö or Ctrl+^, on a US keyboard Ctrl+; or
  Ctrl+`, on a French one Ctrl+²
- the terminal over the whole window: Ctrl+Ä, on a US keyboard Ctrl+'
- the list of the terminal's sessions: Ctrl+Shift+A
- the search in the terminal's output: Ctrl+Shift+G, on a Mac also Cmd+F

| Key | Action |
| --- | --- |
| Ctrl+Shift+C | Copy |
| Ctrl+Shift+V | Paste |
| Ctrl+C with selected text | Copy the selection and clear it |
| Ctrl+C without a selection | Interrupt the program |
| Ctrl+V with text on the clipboard | Paste it; without text the program gets Ctrl+V |
| Ctrl+Alt+V | Save the clipboard's image as a PNG file and paste its path (Windows) |
| Right click with selected text | Copy the selection and clear it |
| Right click without a selection | Paste (Windows) |
| Shift+mouse | Select text even while a program such as Claude Code or vim takes the mouse |
| Shift+PgUp, Shift+PgDn, mouse wheel | Scroll back through the history |
| Enter, Shift+Enter | In the search bar: the next match, the one before |
| Esc | In the search bar: close it, the terminal has the keyboard again |
| 1-9 | In the shell choice: start that shell |
| Enter | In the shell choice: start the shell under the cursor |
| Esc | In the shell choice: cancel |

A program that takes the mouse gets the wheel, the middle and the right button itself. Examples are tmux
with `mouse on`, htop and Midnight Commander. Hold Shift to keep them for the terminal.

You can turn off most of these keys under **Settings > Terminal > Copy and paste**, and the search
under **Settings > Terminal > Shell**.

### Function-key bar and mouse

**The function-key bar** under the panels shows the keys. It changes while you hold Shift, Ctrl or Alt.
A click runs the key.

**On a tab:**

| Mouse | Action |
| --- | --- |
| Click | Show the tab |
| Middle click | Close it |
| Right click | Lock, copy or close it |
| Drag | Move it to where the accent bar shows, a locked tab too |

Esc cancels the drag, and so does leaving the bar. To switch dragging off, use **Settings > Folders >
Start and tabs > Drag tabs to reorder them**. A locked tab has a `*` before its title and opens every new
folder in a new tab.

**In a file list:**

| Mouse | Action |
| --- | --- |
| Click | Put the cursor on the row |
| Ctrl+click | Select the row, or unselect it |
| Shift+click | Select the rows from the last clicked one to this one, instead of the selection |
| Ctrl+Shift+click | Add these rows to the selection |
| Right click on a file | The file's context menu |
| Right click beside the rows or on `..` | The folder's context menu |

`..` is never selected. A click keeps the selection. To change that, turn on **Settings > Folders >
Selection and mouse > A click clears the selection (as in Explorer)**.

### Planned keys

No key is waiting for a later version. The letters of the buttons in a dialog are under
[Prompts and popups](#prompts-and-popups).
