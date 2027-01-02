# Changelog

All notable changes to rCommander are documented in this file.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), the versioning follows [SemVer](https://semver.org/).

## [Unreleased]

## [0.60.0] - 2027-01-02

> **Please read this first.** Most of the user interface was rebuilt on [rCubes](https://github.com/degoya/rCubes) for this version. There may be problems
> that earlier versions did not have. Please report them in the [issues](https://github.com/degoya/rCommander/issues). Settings, connections, keys and
> stored passwords stay as they are.
>
> **To go back**, set **Settings > Updates > Install updates automatically** to **Off**, close rCommander and unpack
> [0.59.0](https://github.com/degoya/rCommander/releases/tag/v0.59.0) over the program files. It opens the same data. The themes Midnight, OLED black and
> Sand show as Fluent there.

### Added

- **Three more built-in themes: Midnight, OLED black and Sand** (RC-130-109), each light and dark, with terminal colours of their own. They are
  designs of rCubes. Settings > About names rCubes with its address.

- **A sign at the pointer while you drag** (RC-130-110) says what letting go does: copy or move, how many files, and where to. The panel that takes them
  gets a thick border, and the status bar names the key. On Windows the sign stays while files of your own computer or from the Explorer are over the
  window, beside the picture Windows shows of them.

### Changed

- **Hold Shift from the start and drag to the other panel to move files** (RC-130-110). Until now only Shift pressed after the drag had begun counted.
  Ctrl copies. Your selection stays as it was, and **Esc** ends a drag inside the window.
- **Most controls come from [rCubes](https://github.com/degoya/rCubes)** (RC-130-109), the building blocks for iced published by the same author:
  buttons, checkboxes, pick lists, text fields, tooltips, progress bars, the menus, the tabs, the command palette and the
  edge of the folder tree, the lists of jobs, of search hits and of the hotlist dialog, the panels' file lists in all their views, the divider
  between the panels, the status bar, the frames of the dialogs, the button bars with their menus and the connection tree. They look and work as before, but for these:
  - In a large text size the checkboxes of the search, of the multi-rename tool, of "Select duplicates" and of Settings > Appearance > Fonts go on in the
    next line instead of out of the window. Words too long for their button end in `...`.
  - A context menu without room below its place moves up and scrolls. In a narrow window the last menus of the menu bar stand behind a button.
  - The symbol sizes of the button bar open in a menu beside "Symbol size".
  - A letter chooses an entry in the menus of the list of jobs and of the connections too.
  - A right click on an entry of a menu runs it, as a left click does. On a drive in the drive menu it opens the context menu, as before.
  - The command palette shortens long names and shows whole rows only.
  - A right click in the search hits chooses the row.
  - Escape puts the old width back while the folder tree's edge, a column or the divider between the panels is dragged. The drag goes on when the
    pointer leaves the window.
  - A file whose row does not fit any more is cut at the lower edge and not squeezed, and the cursor always stands on a whole row.
  - The title of a column that is too narrow ends in `...`. The wheel scrolls the files over the column titles too.
  - A sub-bar inside a sub-bar opens beside its menu instead of in its place, and a `>` marks it. The rows of these menus are all equally high. The
    buttons of the bars act when the mouse button is let go.
  - A click on a folder's arrow in the connection tree opens or closes it. A new name is typed in the row itself; Tab or a click elsewhere takes it, as
    Enter does, and Escape drops it.
    While an entry is dragged, a closed folder opens under the resting pointer, the tree scrolls at its edges and Escape cancels.
  - In a very narrow window the last parts of the status bar are left out.
  - In the list of tabs the path stands right behind the name. Shift+F10 and the Menu key close the history, the hotlist menu and the list of sessions.
- Dependencies updated within their versions, among them `zbus` 5.19.3, `zvariant` 5.15.2 and `rmcp` 3.17.1. The workflows' `install-action` is at
  2.91.12 and `action-gh-release` at 3.1.1, the SFTP test server on `alpine` 3.25.1.

### Fixed

- **No dark area around the active panel without a graphics card** (RC-130-110). Cards have no shadows there any more, only their borders.
- **A server or network drive that does not answer no longer blocks the other panel** (RC-130-110). Until now no function key and no menu entry worked in
  either panel meanwhile. After three seconds the other panel works on, the status bar says so, and **Esc** ends the wait. A command that breaks off no longer
  stops the others. The error log names a slow command, and also the menu or
  dialog that took a function key. When your own keys cannot be read, rCommander says so and uses the standard ones.
- **The weekly S3 tests on GitHub** (RC-130-47) sign their requests themselves; curl 8.5 there signs a replacing copy wrongly. Two tests no longer share a
  folder. The plugin is unchanged.
- **Every menu entry has an underlined letter of its own in German, French and Spanish** (RC-130-105). Nineteen pairs shared one.
- **"Create link" offers a folder on the right side** (RC-130-106): with a server, an archive or a plugin's drive in the other panel, the link's
  place is the folder of the entry itself. The other panel's path stood there before and was read on the wrong side.
- **The list of jobs stays where it was scrolled to** when its context menu opens or closes (RC-130-107). It went to its top before.
- **The connection manager's tree and the Themes tab stay where they were scrolled to** when their context menus open or close (RC-130-108), as the
  list of jobs does.
- **With Num Lock on, the keypad's comma no longer counts as Delete under Linux** (RC-130-109). In a file list with an empty command line it opened the
  question for deleting, in lists and menus it could remove an entry, close a tab or end a terminal, and the digits moved the cursor. They write now, in
  the terminal too.
- **Dialog windows are no longer stretched under Wayland** (RC-130-109, #68). Settings and other windows grew with their content while what they showed
  was only stretched, and clicks went beside their target. Under Wayland they now keep the height they open with and scroll; a height you give a window is
  kept for the next time.
- **"Upload changes without asking" no longer shows an `&`** (RC-130-109), in all four languages; its underlined letter works now. A test finds
  such marks elsewhere.

### Security

- **RUSTSEC-2026-0740, -0741 and -0752 are fixed**, Linux only, with the updates of `zbus` and `zvariant`.

## [0.59.0] - 2026-12-29

### Changed

- **Questions no longer take a double click for an answer** (RC-130-100): a question accepts clicks and touches only once it has
  been on screen for 0.4 seconds, and an answer counts only for the question that was shown. This starts again with each
  question and each step. Escape and the keys work at once.
- **Packing over an existing archive, moving into an archive and disconnecting a network drive with open files** ask a question of
  their own (RC-130-100). Cancel is its default, so Enter goes back; the yes is a button of its own.
- **A connection goes on by itself once its host key is trusted** (RC-130-101): "Trust and save", "Connect once" and a replaced key run what the
  question had stopped - a panel, a terminal, a copy, a connection test, the quick connection, "Run command". Cancel runs nothing, nor does a yes
  after the panel went elsewhere.
- **The context menu says "Delete permanently" where there is no recycle bin** (RC-130-101), as on servers; it asks first. "Delete" did nothing there.
- **The menu Net is now called Server** (RC-130-101), with the quick connection first.
- **The form of a connection is short** (RC-130-102): the server, the user, the sign-in and its secret in front, the other fields under "More details".
  A saved connection has every field it uses in front. A new one is named after its server when no name is typed, with a number where that is taken.
- **"Save and open"** (RC-130-102) saves a connection and opens it in one step, also past the question for the master password.
- **View has submenus** (RC-130-102): Sort by, Filter, Columns, Trees, Bars and side columns. The menu bar rCommander draws opens a submenu in place,
  the Start menu's too.
- **An easy view** (RC-130-103), off by default: View > Easy view, Settings > Appearance > Bars or the command palette switch it (`view.toggle_easy_view`,
  `appearance.easy_view`). It hides the button bars, the command line, the side columns and the separate tree, and shows five short menus, each ending
  with "All commands...". The drive bar ends with "+ Server", which opens the form of a new connection. No other setting changes, every key and the palette go on working, and a covered bar that
  a command shows stays until the easy view is switched or rCommander ends.
- **The system's keychain can open the vault after the start** (RC-130-104), off by default: Settings > Vault, with a warning and the master password.
  The Windows Credential Manager, the macOS keychain or the desktop's Secret Service on Linux keeps a random key, the database the vault's key
  encrypted under it; only both open the vault. It holds for the first opening after the start. A lock, a failure or a second try asks for the
  master password. Switching it off, a new master password, removing the vault and a restore delete both halves. MCP and plugins cannot reach it.
  Tested with simulated keychains; a real macOS keychain and a real Linux desktop are still to be tried.
- **The database is converted at the first start** (migration 0041): 0.58.0 cannot open it afterwards. Back it up in 0.58.0 first.

### Fixed

- **A hidden command line shows while something is typed in it** (RC-130-103), or a quick search or filter in its place. The text stayed unseen, and Enter ran it.
- **A quick connection saved with "Save as connection"** (RC-130-101) no longer fails with "name taken" when it is sent again after the question for
  the server's host key.

### Security

- **RUSTSEC-2026-0724 is fixed since 0.58.0**, Linux only: `zbus` 5.19.1 ignores the header fields that could end the connection
  rCommander follows the desktop's light or dark setting over. The exception noted under 0.57.0 is gone.

## [0.58.0] - 2026-12-28

### Added

- **Whole mails out of Outlook** (RC-130-99), Windows: a mail dropped onto a panel or pasted with Ctrl+V becomes a `.msg` file
  named by its subject. Characters no file name may hold become `_`, and mails with one subject get a number. A mail may
  have up to 1 GiB; Escape cancels, and a failure leaves nothing behind.

### Changed

- **Files out of a ZIP of your own are no longer marked as from the internet** (RC-130-99), Windows: rCommander reads what the
  other program says about their origin. Files from the internet are marked, and so are those it says nothing about.
- `flate2` 1.2.0; packing and unpacking stay with `miniz_oxide`. The workflows' `install-action` is at 2.91.11.
- Dependencies at their newest compatible releases, among them `thiserror` 2.0.27, `syn` 3.0.12 and `zbus` 5.19.1.

## [0.57.0] - 2026-12-28

### Added

- **Files out of a ZIP the Explorer shows** (RC-130-97, #62), Windows: files and folders another program hands over without a
  path can be dropped onto a panel or pasted with Ctrl+V, attachments of a mail among them. They are read in the background
  into the temporary folder, counted in the status bar, and then moved to the folder of the drop with the usual questions;
  a folder on a server works as for other files. Escape cancels, and a file that fails or does not have the size stated for
  it leaves nothing behind. Names that lead out of the folder or that Windows reserves are left out and counted. The files
  are marked as from the internet. The main window has a drop target of its own for this; files with paths are taken as before.

### Changed

- Dependencies updated within their versions, among them `tokio` 1.55.1 and `curve25519-dalek` 5.1.1.

## [0.56.0] - 2026-12-27

### Added

- **The arrow keys go from answer to answer in the questions of a copy or a move** (RC-130-90, #58): Left and Right to the
  button before and after, Up and Down to the row above and below, with *Rename to*, *Compare* and *Cancel* in the round.
  They only move the frame; Enter or Space presses. The same goes for the buttons at the bottom of every other dialog,
  except the questions of an AI assistant or a plugin. In a question without a frame, such as *Delete*, the first arrow
  goes to the safe answer: Cancel, or Skip for a file that exists. Tab, the letters, Enter and Escape work as before.
  A copy's question ignores the arrows still meant for the file list until they pause for 0.4 seconds.
- **Folders in the prompt of Num+ and Num-** (RC-130-92, #60): the box "Also folders" is the setting *Num+, Num- and
  Shift+F2 select folders too*, off as before. The prompt opens with the stored value, and Enter stores a changed box
  together with the selection; Escape changes nothing. Tab reaches the box, Alt with its letter ticks it, and open
  settings show the new value. The masks used last stand below the field.

### Changed

- **A mask ending in `.*` takes names without a dot when selecting** (RC-130-92, #60), as `*.*` always did: `*2021*.*`
  finds the folders `2021` and `Reports 2021`, and files without an extension as well. Only Num+, Num- and their MCP tools.

### Fixed

- **Counted folder sizes stay when you come back to the window** (RC-130-91, #59): the return from another program, the
  file watcher, the end of a terminal command and a finished job read the panel again and no longer drop the sizes counted
  with Space or Alt+Shift+Enter, nor stop a running count. New folders join uncounted, and a folder that changed loses its
  number: by its own time, or because one of rCommander's jobs wrote into it at any depth. One that changes while it is
  counted is counted once more. Ctrl+R by hand still drops every number, and the count goes along when the panels swap
  (Ctrl+U).
- **A panel leaves a drive that was unplugged** (RC-130-93, #61): it goes to the folder it showed last on a local drive that
  is still there, else to the home folder, and the status bar names the missing drive. The other panel stays unless it was
  on the same drive. A drive counts as gone only when two lists of the system in a row miss it and its root is not there
  either, so a slow or sleeping disk moves nothing; network drives, WSL, servers and devices stay as they were. While a
  dialog, a prompt, a typed command line, a drag or a paste is open, the panel waits: what is confirmed names the old folder
  and fails there, never in the new one. A tab in the background moves when it is selected, a locked tab keeps its folder,
  and a panel that shows its terminal waits until it shows its files.
- The archive, checksum, split and combine dialogs refuse when the panel shows another folder by now, as copy and move do
  (RC-130-94). So do the start dialog of the virus check and the question for a program's parameters.
- F5 to F8 and Shift+F6 keep to the folder they were started in also when the panel changes folder right after OK
  (RC-130-95). A target written out in full stands as it is, whatever the other panel shows.
- **F5 and F6 from a server into a folder of this computer** (RC-130-96), Linux and macOS: from a server, an archive, a
  device or a plugin's tree the dialog offered the other panel's folder as a plain path, which was then looked for on the
  file system of the source. It now offers `file:///...`. A path typed by hand is read as before, and Windows is unchanged.

### Security

- **Known and accepted for now: RUSTSEC-2026-0724** in `zbus` 5, Linux only. rCommander uses it to follow the desktop's light or
  dark setting. Another program in the same desktop session could cut that one connection; rCommander then no longer follows
  the setting until its next start. Files, credentials and server connections do not go through it. There is no fix for
  `zbus` 5; the exception goes as soon as iced's `mundy` uses `zbus` 6.9.0 or newer.

## [0.55.0] - 2026-12-27

### Changed

- **"Install and restart" says at once what it does** (RC-130-89, #55): from the click on, the Updates page and the status
  bar show that the update is being installed and that rCommander restarts by itself, with a turning circle and the step:
  downloading, waiting for the queue, checking the file, backing up the database, starting the installation, restarting.
  No percentages. The button rests meanwhile, and a second click or the command from the palette starts nothing.

### Fixed

- **An install that does not go ahead says why, and the button works again** (RC-130-89, #55): on the Updates page as well as
  in the status bar, also for a failed download with the settings closed and for the same reason a second time. Cancel in
  the question before quitting now takes the waiting update back at once; before, the button stayed locked for up to a
  minute and a half.
- The buttons of the Updates page go on in a second line where they do not fit; in German "Install and restart" was cut
  off at the right edge (RC-130-89).
- Two installs asked for at the same moment no longer start two updaters (RC-130-89).

## [0.54.0] - 2026-12-26

### Added

- **Copies within an SSH server are made by the server** (RC-130-87): a file of 1 MiB or more copied from one folder to
  another over the same connection no longer goes through this computer, where the server offers `copy-data` (OpenSSH 9.0 or
  newer). Progress, pause, cancel, the overwrite rules, times and rights stay as they are. Where the server cannot or
  refuses, the file is copied as before. As root, with "verify after copy" and between two connections it always is. The
  speed limit does not apply to it. `transfers.copy_on_server`, on by default, on the page Transfers, tab Servers. A move
  onto another file system of the server, which failed before, is now a copy whose source goes afterwards.
- **Search in a terminal's output** (RC-130-88): Ctrl+Shift+G, on a Mac also Cmd+F, or "Find in terminal" in the menu
  Commands opens a small search bar over the terminal. It finds the typed text on the screen and in the lines above it,
  also across a wrapped line, marks every match and frames the current one. Enter and Shift+Enter go on and back, Esc
  closes. The matches stay on their text while output arrives; above 10,000 the count ends in `+`. The switch is
  `terminal.search` (on); off, the key goes to the program. No MCP tool: the text looked for stays with the person.
- **Follow a growing log file in the viewer** (RC-130-86): Shift+F, or *Follow* in the title row of Lister and Quick
  View, shows new lines as they are written, on this computer and on SFTP and FTP servers; off when a file opens. Only the
  growth is read, in bounded memory. Scrolled up, or with text selected, the view stands still; at the end it runs along.
  A file shortened, replaced or made again is shown anew. While the file or its server is away the text stays and the
  status line says so; following never asks for a password and never reopens a session that was
  closed. A log coloured by the log viewer plugin is followed without its colours. `viewer.follow` (on) offers it.

### Changed

- **The vault's key stays out of the page file** (RC-130-85, #54): while the vault is unlocked its key lies in a memory page
  of its own that the system does not swap out (`VirtualLock` on Windows, `mlock` on Linux and macOS). Where the system
  refuses, the vault opens as before and the log says so once. Not covered: the credentials of open sessions, the
  cipher's own copy of the key, hibernation and crash dumps.
- **Changed terminal keys reach open terminals** (RC-130-88): a key changed in the settings now also works in terminals that
  are already open, not only in new ones.

## [0.53.0] - 2026-12-25

### Added

- **A server inventory's new address waits for you** (RC-130-84): the automatic sync keeps the address and port of a
  connection that holds stored secrets or is a jump host on the way to one, and takes the host's name and folder. The
  status bar says once that a new address waits; the connection and the Inventories page show the old and the new one,
  and "Take over" or "Take over all" takes them as shown. A preview now names the addresses that change. An assistant's
  sync does the same instead of refusing the whole host; `inventory_refresh` answers `held`, `moved` and `moves`,
  `inventory_sources` how many wait.
- **A speed limit for servers** (RC-130-83): one value for all transfers with servers together, `transfers.speed_limit_kib`
  in KiB/s, 0 for none (the default), on the page Transfers and in the queue window. It holds at once for running transfers,
  is shared fairly between them, and never slows a copy on this machine. Copies between two servers count once.
- **Set up key sign-in** (RC-130-82): a button under the form of a stored SSH connection enters a key on the server. The
  window shows the server and the exact line; only a yes appends it to `~/.ssh/authorized_keys`. The new Ed25519 key is
  kept in the vault alone, a key stored with the connection is used instead of a new one. Then rCommander signs in with the
  key alone, and only when that works does the connection use it; the password stays stored. A link, a foreign owner,
  rights that let others write or a file over 1 MiB stop it: the line is shown for entering it by hand. Only a person can
  start and answer it: `connections.key_setup` and `connections.key_setup_answer` have no MCP tool.

### Changed

- **Connections and AI assistants** (RC-130-78): the address and the way of a jump host are changed only in the window
  while a connection with stored secrets goes through it, as those of the connection itself are. An assistant gets
  `endpoint_change_needs_gui`, in an import for that entry alone; names, folders and notes stay
  free to change. A shared credential, or a login script that sends a secret, is taken off a connection in the window.
- **An agent's question about a terminal says which one** (RC-130-81): typing into a terminal, reading it and
  closing it name the panel, the shell and, for SSH, the server beside the number. A terminal moved to the other panel
  meanwhile asks anew.
- Dependencies: `cc` 1.16.0, `pxfm` 0.2.4.

### Fixed

- **Small leftovers** (RC-130-81): a Total Commander import that fails in the middle shows the hotlist entries it wrote at
  once. An export or import that failed after making the vault asks for that master password at the next try, not for a new
  one. A second Ctrl+C while a server's files are still being fetched keeps the first ones for the next time. The message
  for a request that cannot be allowed for the session no longer speaks of write tools.
- **A job ends after a program error** (RC-130-80): a panic in a queued job left it on "running" for ever, and whoever
  waited for it hung. It now ends as failed with the code `job_panicked` and the panic is logged; the jobs behind it start.
  What was half written is removed, a move keeps its source, and an operation of several files goes on or stops as after
  any other error. Files that had arrived before still go to their virus check.
- **A lost connection while an archive on a server is read** (RC-130-79) is reported as what it is, no longer as a plain
  I/O error, a damaged archive or a wrong password. An archive that stays open takes the new session once the server is
  connected again, and a copy out of it to another server waits for the connection and writes the interrupted file anew.
- **A phone or camera that hangs while a file is read** (RC-130-79) no longer blocks the copy for good: after 5 minutes
  in which the device sent nothing the read fails with `drive_timed_out`.

## [0.52.0] - 2026-12-25

### Added

- **Saved searches in Find files** (RC-130-75): the tab "Saved searches" keeps the conditions of both other tabs under a
  name, the start folders only when asked, and takes them back into the fields; the search starts with Enter. A name in
  use is asked about before it is replaced. "Not older than" stays relative, a date stays its day. A search the window
  cannot show whole is not taken over, and one whose plugin is missing says so and never runs without that condition. At
  most 200 are kept, 16 KiB each. An entry this version cannot read is not shown, and stays stored. New MCP tools
  `searches_list`, `searches_save` (replacing one asks first) and `searches_delete`; `files_search` and
  `files_find_duplicates` run one with `saved`, held to the checks of a written-out search.

### Changed

- Dependencies: `wasm-bindgen` 0.2.131 with `js-sys`, `web-sys` 0.3.108; `pastey` 0.2.4.
- GitHub Actions: `taiki-e/install-action` 2.91.8.
- **Shorter help texts in the settings** (RC-130-77), in all four languages: the usual thing first, then at most one
  consequence or limit. What a text no longer says is in the handbook. A test holds the length: 30 words in English,
  35 in the translations.
- **SSH through a proxy** (RC-130-76): the connection manager keeps SOCKS5 and HTTP CONNECT proxies as entries of their
  own, with an optional user and a password in the vault, and any number of SSH connections can choose one. Terminal,
  files, port forwards and chains of jump hosts go through it; a chain takes the proxy of its first jump host. The proxy
  resolves the server's name, and there is never a direct attempt instead: a proxy that is off, refuses or cannot be
  used ends the connect with an error of its own. Export, import, backup and a new master password take the proxies
  along; an export file with proxies needs this version or a later one. An import brings a connection behind a proxy with
  its whole way or not at all, and a proxy whose address it changes keeps no password from before. New MCP tools `proxies_save` and
  `proxies_delete`, and `proxy_id` on the connections; an agent gives no proxy a password, does not change the
  address of a stored one and leaves a connection behind a proxy its way.

### Fixed

- **What happens to jobs when you quit** (RC-130-77): the question before quitting and the message about lost graphics no
  longer promise that every job goes on. Copies and moves usually come back paused at the next start; other jobs end.
  The help on trusted host keys and on the update proxy (`https://` works too) is corrected as well.

## [0.51.0] - 2026-12-24

### Added

- **Always sort folders by name** (RC-130-70, public issue #53): the setting `sort.folders_by_name` under File lists >
  Rows, off as delivered, keeps the folders of both panels from A to Z whichever column and direction the files are
  sorted by. Counted folder sizes do not move them; `panel_sort` and `list_dir` follow it.
- **Reopen a closed tab** (RC-130-74) with Ctrl+Shift+T, from a tab's menu or the menu Commands: the panel's last closed
  tab comes back at its place with its folder, history, sort order, view, name, lock, file filter and cursor; pressed
  again, the one before. Each panel remembers its last 20 until rCommander ends, those of "Close all tabs" too. New MCP
  tool `tab_reopen`, which opens no tab on a network share.

### Changed

- **Saving a workspace names the tabs it leaves out** (RC-130-73): "Save current state as" and "Take current state"
  say how many tabs are missing because they are on a plugin drive or portable device, or over the 32 a panel of a
  workspace holds. `workspaces_capture` answers the same numbers in `left_out`.
- Dependencies: `clipboard-win` 5.5.1, `siphasher` 1.0.6 (RC-130-71).
- The release chain's preflight names finished job files that are not archived yet instead of stopping on them; its
  `archive-jobs` step moves them (RC-130-71).
- **A file copied or moved to S3 storage, or to any plugin's drive that writes files whole, waits for a lost
  connection** (RC-130-72) like every other transfer instead of failing: it is sent again from its start, and when
  the tries are used up the job pauses and can be resumed until rCommander ends. When only the last answer got
  lost, the file there is compared with the source: the same one is not sent again, another one is not replaced
  without asking.

### Fixed

- **Installing a plugin on Windows** (RC-130-71) no longer fails when a virus scanner still looks into the files just
  written: moving the plugin's folder is tried again for up to two seconds.
- **Changing a tar** (RC-130-71) holds an entry's headers to the same limit as opening it.
- A folder is no longer left at "counting" when the panel's drive is gone (RC-130-71).
- The log says when a lent secret is given up because too many wait to be given back (RC-130-71).

## [0.50.0] - 2026-12-24

### Added

- **The virus check's scanner module** (RC-130-60): the crate `rc-scan` asks ClamAV on Linux and macOS about
  contents in memory. It reads clamd's own limits, so what clamd would leave out counts as not checked, and it
  sends nothing to a socket another user could have put there.
- **The virus check as a job of the queue** (RC-130-62): marked files and folders are read one at a time and
  given to the scanner whole; the report keeps every finding and says for each other file why it was not
  checked, also after a cancel. Links, pipes, files over the limit and files that lie only in the cloud are
  not opened, and nothing is written or deleted.
- **The virus check asks Windows' virus protection** (RC-130-61): on Windows `rc-scan` hands a content whole to
  the protection registered with AMSI. `amsi.dll` is loaded at the first question only; no registered
  protection, an error or no answer within 150 seconds is "not checked", never "no finding".
- **The virus check's commands, settings and MCP tool** (RC-130-63): `scan.files`, `scan.test_scanner` and
  `scan.save_report`, and five settings only a person changes. `scan.enabled` is off as delivered: until then no
  scanner is loaded or contacted, the commands answer `scan_off` and `files_scan` is not in the tool list. An
  agent checks files of this computer only, and never keys or rCommander's own data. The scanner is tried only
  when a person asks for it. A check that does not start says why: no scanner, refused, no answer in time or an
  answer that is none (`scan_no_scanner` with its `reason`).
- **"Check for viruses" in the window** (RC-130-64): once switched on (Settings, Programs, Virus check) it stands
  in the File menu, the right click and the command palette, and takes a key and a button. A window lists the
  findings, what was not checked and why, and what had no finding, which it does not call clean. From it a
  person goes to a file, moves marked ones to the recycle bin after a question - a file that changed since
  stays - and saves the report. Results that come while a dialog or other results are open wait and are shown
  after them. Switched off, nothing of it shows but the switch.
- **The virus check on servers, on plugin drives and in archives** (RC-130-65): before a job loads anything over
  a network it asks a person with the number of files and bytes; "No", or switching the check off, loads nothing.
  A file whose connection breaks off is read again from its start or stays unchecked. An archive with encrypted
  entries, one past the archive limits and one whose list cannot be read is "not checked", never "no finding"; so is a RAR
  archive without UnRAR set up, and on a drive that tells no size a file whose end is not certain. On
  request every entry of an archive has a line of its own (`archives`, also of `files_scan`), read in memory and
  one level deep. Agents still check files of this computer only, archives that lie there included.
- **The virus check after unpacking and after copying from a server** (RC-130-66): two switches, both off as
  delivered and without effect while the virus check is off. The files that were just written, and nothing beside
  them, are checked in a job of their own once the copy is over; a finding or a scanner that is missing changes
  nothing of the copy. The results open only for a finding or a file that was not checked (empty and tiny ones
  aside), after an agent's copy only for a finding; otherwise the status line has the counts. The check of an
  agent's copy reads what agents may read, and an agent sees the counts of a person's checks, running or finished,
  and no name.

### Fixed

- **A restore that fails keeps the last changes of the current database** (RC-130-68): what an earlier crash
  left in its write-ahead log is written into the database before anything is moved. Where that fails, the
  restore waits for the next start.
- **The copy of the old database that an interrupted restore left behind is removed** (RC-130-69) by a later
  start, once the current database has opened.

## [0.49.0] - 2026-12-24

### Added

- **An assistant's question names what it is about** (RC-130-31): beside the arguments of a call the
  question shows the server with user, address and jump hosts, and the name behind a number: the hotlist
  entry, the login script, the connection, the program a button starts. The answer holds for exactly that.
- **New codes for MCP clients** (RC-130-26, RC-130-28, RC-130-31, RC-130-50, RC-130-51): `target_changed`
  (what a question named was changed before the call ran; a confirmation code asks anew),
  `changed_since_compared`, `names_left_out` and `sync_trash_unavailable` (synchronizing),
  `packer_same_format`, `same_archive_name`, `source_changed` (until now `verify_failed`) and
  `archive_unchecked` (packing). `dirs_compare` also answers `incomplete`, `unsure` and the state
  `not_compared`.
- **The handbook's keyboard page starts with the keys people use** (RC-130-49), then goes by task; the
  commands without a key have a page of their own, and the settings page opens with an overview.

### Changed

- **Deleting out of a duplicate search checks first that an unchanged copy stays** (RC-130-53) and asks where
  none does; the MCP tools refuse it with `last_copies` unless the call says `delete_last_copies`.
- **`queue_load` asks when a job of the list writes to a server** (RC-130-31), and names every such server;
  a list that only fetches from one does not ask. A call that writes to a panel's folder without a question
  runs on the panels it was judged on, or ends with `panel_changed`.
- **MCP's write protection has one rule for links, combined files and linked repositories** (RC-130-32): a
  symbolic link or junction is judged by its name, a combined file by the name it gets, and `.git` as a file
  and the repositories inside a repository are protected. A person copies worktrees and submodules; the
  window is not affected.
- **The queue keeps up to 100 000 unfinished jobs over a restart** (RC-130-35), where it kept 200; the limit
  of `transfer_jobs` can be raised to 1 000 000, and a lower one stored earlier no longer counts.
- **The settings ask before one plugin version is removed, a theme deleted or a file replaced by a theme's
  export** (RC-130-55), and say what follows.
- **Archives open within limits for names, depth and headers** (RC-130-33), RAR and plugin formats within
  those for names and depth; beyond them the archive is refused with `archive_limit`. Ordinary archives open
  as before.
- **The approval of a plugin's connection holds for the use of the credentials it was given for**
  (RC-130-30): a version that uses them otherwise needs the approval again, and the install preview names
  them. Approvals given before stay. A connection can be renamed and moved without touching its address,
  approval or credentials; a form or a secret source's page that is out of date is refused.
- **Synchronizing without a recycle bin runs whole or not at all** (RC-130-50): when a side with entries to
  delete has none, no job is queued. F8's question says beforehand where there is no recycle bin.
- **Editor windows ask before they drop changes** (RC-130-52): own commands, button bars, workspaces,
  internal associations and login scripts offer Save, Discard and Cancel on closing, before another entry
  and before rCommander ends. A filter no longer changes the form while it has changes.

- **Dependencies at their newest compatible versions**: zune-core 0.5.6, zune-jpeg 0.5.19.

### Fixed

- **A file on S3 whose name holds the access key ID keeps its name** (RC-130-54): it was shown, and looked
  for, under another one. The secret key, the token and the signatures stay hidden in every answer.
- **A restore waits until nobody has the database open** (RC-130-24): with another window or an
  `rcommander mcp` still running, the start leaves the restore for later and says what to close. If the last
  check fails, the old database is put back.
- **Synchronizing acts only on what the comparison showed** (RC-130-26): a file changed since then is not
  deleted, and replacing it asks, or fails for that file where nobody can be asked. Names a listing leaves
  out and folders that cannot be read are counted and never lead to a delete; an unreadable folder no longer
  ends the comparison. The mode chosen while comparing holds, and the form fits the smallest window. S3
  storage 0.2.1 counts such names too.
- **A move compares an older partial file whole before it continues it** (RC-130-25); where it differs, the
  file starts over. A moved link to a folder stays when something below it was left out, and a multi-rename
  whose connection broke during a step looks whether the step happened and goes on.
- **Jobs that change the same archive run one after the other** (RC-130-28). Packing with "overwrite"
  replaces only the archive that was there when it was submitted; one changed since stays
  (`archive_changed`). Another try reads the sources anew, and an empty file written to while it is moved
  into a plugin's archive stays. Files out of a plugin's archive are refused for another one of the same
  format, and a changed plugin archive says how many entries could not be compared.
- **Two entries of one name are refused an archive each** (RC-130-51) before anything is written.
- **A source that grows while it is copied replaces nothing on a plugin's drive** (RC-130-27). A server that
  used up a call's time counts as a lost connection, cancelling ends a running read at once, a folder that
  is not empty is told as such, and S3 storage refuses a listing with keys of another folder.
- **Escape ends the wait for a server** (RC-130-39): connecting, logging in, the first entries of a folder,
  a terminal; the panel stays where it was and both panels take keys again. Calls over MCP are not affected.
- **A server with several addresses is reached when the first does not answer** (RC-130-34): SFTP and FTP
  try the next one beside it. The time a person or a secret source takes for a password, key or code no
  longer counts towards the SSH login's 30 seconds. An FTP listing may take 300 seconds while data keeps
  coming, and names that begin with a blank are kept.
- **Find results and the branch view stay in the panel after a file operation** (RC-130-35), with the cursor
  and the rest of the selection.
- **A search with Everything misses nothing** (RC-130-36): when it finds more than the 100 000 results it
  hands over, the folders are searched instead.
- **An update check without a connection keeps the known offer** (RC-130-37) and its download; the page no
  longer says at the same time that there is nothing newer.
- **Windows keep what was typed** (RC-130-38): storing a login script's secret keeps its unsaved steps, a
  locked vault asks for the master password and saves afterwards, and "Insert button" keeps the open bar's
  changes. Deleting a login script or a hotlist folder with entries asks first, the arrow keys go through
  all kinds of a new connection, closing the quick connection ends the attempt, and more than 10 000 files
  dropped or pasted are said instead of passed over.
- **Unsaved changes in the compare window are asked about in more places** (RC-130-46): on Cmd+Q on macOS
  (with the menu bar on) and on the window's X while a line is typed. A line only opened is no change, and
  leaving the edit mode keeps the line typed. An update looks again before the updater starts, and one the
  updater gave up can be installed again without a restart. After a lost graphics device the message names
  them.
- **Values of content plugins no longer stay empty** (RC-130-29) after a cancelled call, a read error or a
  slow first pass.
- **After a rollback and an update the announced version of a plugin runs** (RC-130-30), and what a secret
  source lent is given back before plugins are switched off, rolled back or removed.
- **Checksum and `.crc` files in Windows-1252 find their files** (RC-130-40). A folder that takes no new
  file is reported before the hashing, and where case counts, `README` and `readme` have file comments of
  their own.
- **An SSH terminal closes although its program reads nothing** (RC-130-44). Tabs imported from Total
  Commander keep their names, both connection imports name the port forwards they could not add, and a
  folder on a phone opens although a file goes away meanwhile.
- **The accent colour is readable as text in every built-in theme** (RC-130-45), also with an accent of your
  own; where it is too close to the background, text takes a darker or lighter shade of it.
- **An export makes the suggested folder** (RC-130-51), and its note says that only the ticked parts go into
  the file. Commands run as administrator get folders on mapped drives as UNC paths in their parameters too.
- **Texts name pages and settings as shown** (RC-130-41, RC-130-50), the FTP messages advise what the form
  offers, and the settings of the JSON, XML and SVG viewers have names.
- **The SDK's two example servers have names of their own** (RC-130-17), `cabinet_server` and `list_server`: both
  were `server`, and a build of the workspace could fail on it.
- **Internals** (RC-130-42, RC-130-43, RC-130-48, RC-130-49): the preflight runs its stages side by side, a
  stopped script keeps its build slot while the build runs, the job index is checked against its files and
  the wiki export refuses links to missing headings; tests for three error codes, unused code removed, and
  helpers the bundled viewers shared stand once in `rc-plugin-kit`.

## [0.48.0] - 2026-12-23

### Added

- **A complete example for every plugin kind** (RC-130-17): beside the templates, `sdk/examples/`
  holds three small plugins with tests and a README that walks through the code - `key-cabinet`
  (secrets: a key lent with a reason, an end and an account of its own), `machine-list` (inventory:
  a list read page by page) and `subtitle-compare` (compare: two `.srt` files cue by cue). The first
  two bring a small server with invented data. None is part of a package;
  `scripts/check-sdk-scaffold.sh <name>` builds and checks one, and `scripts/check-sdk-templates.sh`
  fails when a plugin kind has no template or no example.
- **Plugin contract 0.10.0: the version of a file** (RC-130-13): a file system or connection plugin
  can answer a token for a file's contents (`stat-version`) and read, replace and remove a file as
  that version alone. A copy ends with "the file changed" also when another file of the same size took
  its place within the same second, a move keeps the original then, and an overwrite asks again when
  the target is another by now. S3 storage uses the `ETag` with `If-Match`, Memory drive a count of
  its writes; without a version, size and time are compared as before, and older plugins run
  unchanged. Unpacking no longer counts a file as done when a target appeared meanwhile, and asks
  about it again. A failed copy leaves the file under the target's name alone where versions are
  known, a part of a source that changed is not continued, and a copy that breaks off within a plugin's
  drive no longer replaces the target with what it had.

### Changed

- **What this version was tested against**: the live suites ran against OpenSSH, vsftpd, Pure-FTPd and Garage.
  Amazon S3 itself was not tested, and neither was ProFTPD in this run. Garage compares `If-Match` when a file
  is read, not when it is written or removed; there a last look right before the request protects the file.
- **Dependencies at their newest compatible versions**: ssh-encoding 0.4.3, thiserror 2.0.24, pxfm 0.2.3; the
  workflows' actions action-gh-release 3.1.0, install-action 2.91.7 and the current rust-toolchain.

### Fixed

- **Deleting inside an archive applies to the archive the entries were chosen in** (RC-130-19): a job
  took the numbers of the entries, and when an earlier job or another program had changed the archive
  before it ran, they named other entries, which were removed. Such a job now ends with
  `archive_changed` and removes nothing. An update of an archive no longer clears away the temporary
  file of another job still at work on it.
- **Moving into an archive keeps a file that changed meanwhile** (RC-130-22): a source is removed only
  if it is still the file that was packed; one changed since stays and is listed as a failure of the
  job. It used to be deleted, the change with it.
- **Quitting asks about unsaved changes in the compare window** (RC-130-20), and so do installing an
  update and the restart after making a copy portable; a line still being typed counts. They were
  dropped without a question. An update that installs when idle waits.
- **A connection whose server was changed gets a new session** (RC-130-23): after a change of host,
  port, user or jump host an SSH session still open was used on, so files and commands kept going to
  the server before. The next use connects to the new one, panels on the connection leave it and its
  port forwards end; terminals and jobs already running finish where they began. A transfer that lost its
  connection or waited for a restart does not go on at another server: it ends or pauses with `server_moved`.
- **Saved queue lists keep the settings of their jobs** (RC-130-21) when they are loaded, at the start
  and in the window; `queue_save` with `restore_on_start` asks when a job of the list overwrites.
- **The install preview calls only new rights new** (RC-130-16): every right of the package stands
  in the preview; "Asks for more than before" names only what the installed version could not do or
  reach: a moved target, files newly claimed, and now also files claimed by their leading bytes, a
  new right in the plugin's own tree (such as deleting), a packer's new right to change archives, a
  source that begins to lend secrets, another kind of plugin. A first installation and the same
  version no longer show it.
- **A plugin whose signing key is trusted under another key id is refused** (RC-130-15) with
  `plugin_key_other_id`, in the preview already, naming the key id its author has to sign under. It was
  reported as installed and never ran. A revoked key is refused as revoked under every key id.
- **Tabs on plugin drives and on connections come back after a restart** (RC-130-14): a tab on a
  plugin's drive opens in its folder again. A tab of an SFTP, FTP or plugin connection, dropped until
  now, stays with its name, lock, sort and view and says "Not connected yet"; selecting it, Enter or a
  click in the panel connects, and nothing else does: the start contacts no server and asks for no
  password. A plugin that does not answer within two seconds leaves its tabs unopened instead of losing
  them. MCP: `unconnected` in the panel state and `tab_list`, the new code `not_connected` from calls
  that would have to connect, and `tab_select` connects.
- **A plugin's own settings carry their labels** (RC-130-18): the settings page shows the text the
  plugin ships for a setting, in the person's language or in English, where it showed the internal
  key. MCP: `label` beside `name` in `plugins_list`.
- **The SDK templates show more of their contract** (RC-130-17): `packer` adds and deletes, `content` has
  a field with units, `filesystem` renames, continues a cut-off copy and asks the person, `connection`
  writes, `secrets` lends, `compare` has a setting and `inventory` logs; every README names what its
  template leaves out, the manifest entry it takes and a bundled plugin that has it.

## [0.47.0] - 2026-12-23

### Added

- **The plugin host runs file system plugins** (RC-120-41): a plugin of the kind `filesystem` lists,
  reads and changes a tree of its own, and may put questions to the person while it works - at most
  eight a call. What its manifest does not name is refused before it runs. With it the SDK template
  `filesystem` (`rcommander plugin new --type filesystem`), the conformance check `filesystem_tree`
  and the example plugin "Memory drive", a drive of 32 MiB in memory (in the sources, not in the
  packages).
- **The plugin host runs connection plugins** (RC-130-09): the same tree on the server a person
  entered. The plugin reads the form's fields, sends and receives files through rCommander, and
  reaches nothing without an approved address. Conformance check `connection_offline`.
- **Connections of connection plugins** (RC-130-09): stored with their form, address, approval and
  secret slots, each opened as a drive of its own at `<scheme>://<id>/`. A changed address or signing
  key drops the approval and the secrets, and a plugin signed by another key than the one shown is not
  saved for (`plugin_connection_other_key`). A write there asks an agent's person first, who sees the
  host and port; the agent sees the name. Running uploads have three seconds to take their parts back
  when rCommander ends. A file replaced while it is read ends the reading (`plugin_file_changed`), and
  a move then keeps it. MCP reads `plugin_connections_list`; saving and deleting are the window's. A folder of the connection manager
  with such a connection inside is not empty.
- **A packer says whether it knows a compression level** (RC-130-05): the feature `level` in a packer
  manifest's `[packer] features`. Without it the pack dialog shows no level, `archives_pack` refuses
  one with `packer_feature_missing`, and the plugin is always told the default.
- **Extensions given to a packer or taken from it** (RC-130-06): `plugins.associations` decides packer
  plugins too - `dat=<plugin id>`, `cpio=no-packer` - for the panel, Enter, unpacking, the search in
  archives and the MCP tools alike. Built-in archive formats stay built in, stored values keep
  their meaning, and only a person changes it.
- **Find files by a content plugin's field** (RC-130-01): a condition field, comparison, value on the
  Advanced tab (`image.width.px >= 1920`) and as `plugin_field` of `files_search` and
  `files_find_duplicates`. Numbers, dates and times take `= != < <= > >=`, texts `= != contains`,
  switches and choices `= !=`. Name, size, date and attributes go first, the text inside last; a file
  without a value never matches, and Stop ends a running plugin. A field that is not on offer, a
  comparison or a value that does not fit is refused before the search (`search_field_unknown`,
  `search_field_compare`, `search_field_value`). Over MCP a file the read guard keeps is not read, no
  hit and not counted.
- **Multi-rename: fields of content plugins in the masks** (RC-130-02): `[=prefix.field.unit]` in the
  name and the extension mask, the unit optional, characters of the value after a colon
  (`[=image.width.px:1-2]`), and a list of the enabled plugins' fields in the dialog. The files are read
  in the background and the preview shows the values as they come; an entry without a value, or with one
  still to come, is a conflict (`field_missing`, `field_pending`) and stops the run. A value is made fit
  for a name before a mask sees it, and the whole name is checked as any other. Start and
  `multi_rename_apply` rename exactly to the names previewed or, when a file or a value changed since,
  nothing (`rename_preview_outdated`); `multi_rename_preview` and `multi_rename_apply` take the
  placeholder, `multi_rename_apply` also `expected_names`. A field no enabled plugin has is
  `rename_mask_field_unknown`.
- **Synchronize directories compares by a content plugin's field** (RC-130-03): chosen per run in the
  dialog ("By plugin field", off by default) or with `by_field` in MCP `dirs_compare` and
  `dirs_sync_apply`. Files with the same value are equal; where only the value differs the pair is
  shown as different and nothing is proposed for it, so the field never adds a copy or a delete to
  the plan. A pair without a value on a side - also a plugin that fails, a file on a server, in the
  cloud only or protected - is compared as without the field, marked and counted (`not_comparable`).
  New code `plugin_field_unknown`.
- **Content plugin fields in MCP `list_dir` and `panel_sort`** (RC-130-04): `list_dir` takes `fields`
  (at most 8, `image.width.px`) and answers their values for the files of the page; a slow value is
  null with `pending` true and not waited for. `panel_sort` takes the key `plugin` with `field`; the
  panel's state says `sorting` until every file has answered, then `list_dir` of that folder is in the
  same order. A protected file has no value and stands with the files without one, by name; what the
  window read before the MCP server was there is let go.
- **Plugin contract 0.9.0** (RC-120-41, RC-130-09, RC-130-11): the worlds `filesystem-plugin` (a tree
  of its own in the drive bar) and `connection-plugin` (the same tree on the server of a connection),
  with the interfaces `ask`, `connection` and `http-streams`; `[filesystem]` and `[connection]` in the
  manifest and the grant `sign`, a request signed by rCommander, never by the plugin. A secret source
  may name `net_http = { entered = true }` with `secrets`, and one that lends is asked through
  `checkout-for`, which names the server and may answer the account the lease is for. Plugins built
  against an earlier contract keep running; the bundled ones are rebuilt against 0.9.0.
- **Secret sources in the network** (RC-130-11): a plugin that asks a vault that lends secrets reaches
  the one address a person entered and allowed under Connections, Secret sources. Its access lies in
  the vault, goes to that address only and never to the plugin; another address, or a plugin signed
  by another key, drops both. A lending source of contract 0.9.0 is told the server and may lend an
  account with the secret: it logs in for that SSH or FTP session, the status bar names it, and
  nothing stores it. A failed or tested FTP login gives the secret back as SSH does. MCP reads only
  whether an address is there and allowed; it does not search such a source
  (`secret_source_search_gui_only`), and the list of trusted certificates over MCP holds those of FTPS
  connections and inventories. When such a plugin fails for a reason of its own ("the
  token has expired"), the window shows its text behind its name, in a search, a test and a login;
  the text's parameters only in a search and a test. A session that was lent an account keeps it: when
  the lease has ended, sudo and login scripts say so (`secret_source_lease_ended`).
- **rCommander signs a connection's requests itself** (RC-130-09): with `sign` in a connection plugin's
  manifest every request goes out with AWS Signature Version 4, body included, to the entered address
  only and its path exactly as signed. The plugin sees neither key nor signature: the slots are filled
  into no marker, and what a server repeats of them is masked in answers and log lines. Parts of up to
  64 MiB, four at once in the whole program; a refused clock is `plugin_clock_wrong`, not "access denied".
- **S3-compatible storage as a drive** (RC-130-10): the bundled plugin `s3-storage`, the first of the
  `connection` kind. A connection names the address, the region and, optionally, one bucket; without
  one the drive lists the buckets. Folders are listed page by page, files read from any position,
  written whole or - above 16 MiB - in parts that are taken back when the upload fails or is
  stopped, renamed by a copy on the server (up to 5 GB) and deleted; a new file never replaces one.
  rCommander signs the requests, the plugin sees no key. Keys that are no path are counted, not
  shown. Path-style addresses only; the live suite `scripts/live-tests.sh s3` has a Garage server,
  AWS itself is untested. The SDK has a template `connection`: a file listing over HTTP with one token.
- **Connections of plugins in the connection manager** (RC-130-09): "New connection" offers every
  installed connection plugin beside the servers. The form asks for name, folder, address and what the
  plugin's manifest names, one hidden field per credential, and for the approval of the address by name;
  another address drops approval and credentials. The connections stand in the tree in their folder with
  their state in words, and open in the panel with Enter, a double click or Open. The preview of a
  file-system or connection plugin's package says its address, its rights and what it reaches.
- **A file-system plugin's tree works like a server's folders** (RC-120-41): `<scheme>:///folder` in
  a panel, the viewer, the queue and nested archives. Each plugin runs at most as often at once as
  its manifest allows, listings before transfers, and ends a minute after its last use. A folder's
  names are checked as a server's are, and one of more than a million entries is refused
  (`plugin_listing_too_large`). A copy goes under a part name and is continued only where the plugin
  can append and rename. Switched off, updated or removed, a plugin's panels go to the home folder; a
  place it had is `plugin_tree_missing`. A scheme is one plugin's (`plugin_scheme_taken`). What a
  plugin says of its own failure is shown behind its name. MCP takes the same locations
  (`list_dir`, `files_stat`, reads, `ops_*`; `plugins_list` has `filesystem` with `scheme` and
  `features`) under a server's guards, and never passes a plugin's question on.
- **File-system plugins in the window** (RC-120-41): the drive bar and the drive menu list each
  plugin's tree with its name, the path bar writes it `<scheme>:///folder` with a button per folder,
  and the Plugins page says its address and what it may do there. A plugin may ask yes or no, one of
  up to sixteen options or a line of text: the dialog names the plugin, says that the question is
  not rCommander's, and one question of a plugin is shown at a time. It ends as dismissed with
  Escape, with the call that asked and when the plugins change; MCP neither sees nor answers one
  (`plugins.answer` is window-only). New code `plugin_question_not_found`.

### Changed

- **The release chain waits for Mac runners** (RC-130-07): jobs GitHub dropped without a runner are
  started again until they run, for 12 hours at most, in the candidate's run and now in the
  Release run too, which the chain follows to its end.
- **Libraries current** (RC-130-08): rmcp 3.17, zip 9.10.1, wasmtime 52.0.1, sevenz-rust2 0.30,
  lzma-rust2 0.27 and the other updates.
  wasmtime 52.0.1 has the fixes for RUSTSEC-2026-0691, -0692 and -0693. The plugin host runs with the
  default stack sizes and without Winch and the garbage collector, so none of the three reached it.
  `scripts/check-sdk-scaffold.sh` builds with the repository's toolchain also where `target/` is a link.

### Fixed

- **A secret lent for a jump host goes back when the session ends** (RC-130-11): it stayed checked
  out until rCommander quit or the lending system ended it. The same after a failed, cancelled or
  test login through the jump host, and never while another session still goes through it.
- **A return the lending system did not take is repeated** (RC-130-11): before the next checkout from
  that source, after a while and when rCommander quits; the window says so once. Until now it was
  tried once.
- **MCP answers a panel's sort order** (RC-130-04): `sort` in the panel's state and in a workspace's tabs
  is `by` and `descending`; the field was named `key`, whose value the mask hides from an agent. A
  workspace saved with `key` is still read.

### Security

- **SSH: the host key is checked again when a running session renews its keys** (RC-130-08): russh 0.67.1
  refuses a server whose key changes there (GHSA-2g9f-8rqf-xc75), and bounds what an unread channel
  may hold.

## [0.46.0] - 2026-12-22

### Added

- **Packer plugins write** (RC-120-40): a plugin whose manifest has the feature packs (Alt+F5,
  `archives_pack`), and adds to and deletes from an archive (`archives_add`, `archives_delete`). It
  writes beside the archive; the result is listed again through a fresh store and held against what
  was asked before it takes the old one's place, and only then a move removes its sources. New codes
  `packer_feature_missing` and `plugin_format_taken` (a second packer of an installed format is
  refused at install). The extract job asks a sequential archive for its entries in one call.
- **Bundled plugin "cpio archives"** (RC-120-40): `.cpio` archives (newc, with and without checksums)
  opened, unpacked, tested, packed, added to and deleted from.
- **Content plugins, the plugin host** (RC-120-42): the plugin contract 0.8.0 has the kind `content`,
  a plugin that reads fields from a file for columns. `[content] prefix` in the manifest, one
  sandboxed store per folder, 2 s per file and a slow pass with the plugin's own time; every value is
  checked, and a bad one leaves its own cell empty. `rcommander plugin new --type content` writes a
  scaffold, conformance asks `content_empty_source`. New bundled plugin **image facts** (`image-info`):
  width, height, colour depth and megapixels of PNG, JPEG, GIF, BMP and WebP pictures, from their
  headers alone. The other bundled plugins are rebuilt against 0.8.0; plugins built against an earlier
  contract keep running.
- **Columns filled by content plugins** (RC-120-42): a column set takes the fields of the enabled
  content plugins, one entry per unit (Settings, page File lists, tab Columns), and a panel sorts by them.
  The values are read in the background for the rows on screen, slow ones after the others, kept in
  memory (100 000 at most) and only for files on local drives and in WSL; a sort asks every file of
  the folder, counts in the column's header and sorts once, files without a value last. A column
  whose plugin is off or gone stays empty and says why. `column_sets_create` and `_update` take such
  a field by its keys.

### Changed

- **Windows: system libraries come from System32 alone** (RC-120-81), those of the import table and
  those loaded later by name.
- **A release needs no Mac runner** (RC-120-99): with a valid candidate, `adopt` exchanges the macOS
  bundles' plugins on Linux and brings the ad hoc signature up to date (`scripts/lib/bundle_seal.py`),
  byte for byte as `codesign --sign -` writes it, checked before and after. The candidate's run
  checks both adopted bundles with the real `codesign` and starts them, on an Apple Silicon and an
  Intel Mac (`adopted-bundle` in `ci.yml`).
- **Jobs of an MCP client check their targets while they run** (RC-120-40), entry by entry, beside
  the check when the call is made. A refused entry is listed with `protected_target`; the job goes
  on with the others.

## [0.45.0] - 2026-12-22

### Added

- **The key exchange is named and held to post-quantum first** (RC-120-57): "Test connection" says
  which key exchange an SSH or FTPS server negotiated, `connections_test` answers it as
  `key_exchange`, and the debug log has it. `mlkem768x25519-sha256` (SSH) and `X25519MLKEM768` (TLS)
  were the first choice already; tests now hold that for SSH, FTPS, the self-update and inventory
  plugins, and that a server without them is still reached. `deny.toml` bans `ring`, `openssl` and
  `native-tls` as built dependencies.
- **Packer plugins: search, MCP fields, proofs** (RC-120-40): Search archives (Alt+F7, `files_search`)
  also looks into archives an installed packer plugin reads, by name and by content, under the limits
  of the built-in formats, which still come first; a plugin switched off opens nothing. `plugins_list`
  names a packer's format and features (`packer`), and `archives_pack` answers a plugin's format with
  `unsupported`: reading only, for now. New tests: Windows' reserved names from a plugin's listing, a
  crash while unpacking (no partial file, the old one kept), a `list` that never answers.
  `scripts/check-sdk-scaffold.sh` builds, packs and checks a fresh scaffold of every kind;
  `scripts/perf.sh --packer` measures a packer against the zip backend.

### Changed

- **Wasmtime 52** (RC-120-19): the plugin host on wasmtime 52.0.0 (Cranelift 0.139), one wasm-tools
  line (0.264) in the lock again. The WIT contract and the plugins' limits are unchanged; new tests hold
  a plugin's memory and its fuel to their limits on the engine itself.
- **sevenz-rust2 0.29 and quick-xml 0.43** (RC-120-19), the latter in the Office viewer 0.1.3.
  lzma-rust2 stays on 0.26, the line sevenz-rust2 0.29 asks for.
- **A large batch enters a stopped list in linear time** (RC-120-88): a job that enters its lane no
  longer asks every job waiting before it. Selecting by a mask no longer holds the panels' state while
  it matches a large folder; `perf panel-lock` times such holds.
- **A release checks who writes in public** (RC-120-98): public commits and tags carry the identity set
  in the public clone itself, no longer the development checkout's, and it has to be the author,
  committer and tagger of the last public release (`RC_PUBLIC_IDENTITY_CHANGE=1` for a change on
  purpose). Before anything is pushed, started or deleted on GitHub, `gh` has to be signed in as the
  owner of the public repository. `release-start.sh` and the `preflight` step ask both within seconds.

- **Windows looks for libraries in fewer places** (RC-120-81): general hardening, the first part. A
  terminal's loader takes its libraries from System32 (`vendor/shared_library`), and the working
  directory is no longer searched. The larger change stays open in the job.

### Fixed

- **MCP write protection, follow-up** (RC-120-97).
- **The release start took a notice from ssh for an existing tag** (RC-120-98), and the detached chain
  did not find `cargo-nextest` without `~/.cargo/bin` on `PATH`.

## [0.44.0] - 2026-12-22

### Changed

- **Own commands and buttons quote more names** (RC-120-96): on Windows `%S`, `%R`, `%P%S` and `%T%R` put a
  name in double quotes also when it holds one of `& , ; = ( ) ^`, not only a blank, so `cmd /c` and
  batch files get it whole. `%Q` still turns the quotes off.
- **A release publishes the packages that were tested** (RC-120-92): the public CI of the release
  candidate builds the packages of all five systems, and `release.yml` publishes them with the signed
  plugins put in when the tag is on exactly the candidate's commit; without such a run it builds them
  as before. `--hold-push` ends the release chain before the push, and a push of the wiki or the
  website that is refused is handed over instead of turning the chain red.
- **Faster checks on GitHub, steadier tests** (RC-120-93): the bundled plugins are packaged by the
  small binary `rc-plugin-pack` instead of the whole program, beside the other checks; a push to
  `main` runs no test again that a green run ran for the same tree (`scripts/ci-gate.sh`), and
  `ci-cache.yml` keeps the caches warm and one generation of each. The ignored tests run every week
  (`live.yml`, `scripts/ignored-tests.sh`); a test that misses its program fails in CI instead of
  skipping; `scripts/prune-target.sh` clears old builds out of `target/`.
- **Code scanning leaves out test code** (RC-120-84): CodeQL runs from `.github/workflows/codeql.yml`
  with `.github/codeql/codeql-config.yml` instead of GitHub's default setup.
- **wasmtime 51.0.2** (RC-120-83): the fixes for RUSTSEC-2026-0691, -0692 and -0693. The plugin host
  runs with the default stack sizes and without Winch and the garbage collector, so none of the three
  reached it.
- **Dependencies brought up to date** (RC-120-83, RC-110-98): among them russh 0.66.2 with the final
  ssh-key 0.7, ssh-encoding and ssh-cipher 0.4, rmcp 3.16, tokio 1.55, zip 9.10.
- **Access keys on Save and Cancel** (RC-120-94): Save carries its underlined letter only in the editor
  windows (associations, button bars, own commands, workspaces), where Enter can belong to a field;
  gone from the hotlist, the file filter, the comparison and its question. Cancel and Close carry none
  any more (button bars, portable copy). The same in all four languages, held by a test.
- **sccache's directory comes from its own config file** (RC-120-94): `scripts/lib/lock.sh` reads
  `[cache.disk] dir` instead of naming one machine's folder.

### Fixed

- Pasting an image into a terminal on Linux and macOS writes it into a folder of the user's own, no longer under
  the shared `/tmp`; a button bar imported from Total Commander leaves out symbols and sub-bars on another machine's
  share (RC-120-95).
- A copy whose source ends before its stated size is listed as such; a file whose rename succeeded just as the
  connection broke is no longer sent again; the flush at the end of a large move to a slow medium has up to five
  minutes; the part file of a local copy has no more rights than its source; an updated archive keeps its rights, and
  one reached by a link is changed where it lies (RC-120-95).
- A database written by a newer rCommander is named as such at the start, in the user's language (RC-120-95).
- **MCP asks and refuses in the places it left out** (RC-120-89): `connections_create`,
  `connections_update` and the three imports of connections ask before a host and port no saved
  connection has, as `connections_save` does; `files_split`, `files_combine`, `files_compare_apply`
  and `files_set_comment` ask before they write onto a server or a portable device (the first three
  not where the file already lies there). `protected_target` now also covers a folder copied or
  moved out of an archive, a link below the target that leads into a protected place, and a folder
  renamed - or renamed back by `multi_rename_undo` - so that its content would be protected.
  Contract: `connections_create`, `connections_update`, `connections_import_ssh_config`,
  `import_total_commander`, `import_remote_desktop_manager` and `files_compare_apply` take
  `confirmation`.
- **A long path no longer runs out of a dialog's note** (RC-120-94): `theme::fit::prose` breaks a word
  wider than its line between glyphs (`Wrapping::WordOrGlyph`), as the design guidelines say.
- **A drive or device list that comes late is asked again at once** (RC-120-93): its question is
  closed before the change is announced, not after.
- **A release job gets its own secret only** (RC-120-84): the Homebrew tap, the Scoop bucket and
  winget are three jobs of `release.yml` instead of one matrix over `secrets[matrix.secret]`, for
  which GitHub hands the runner every secret of the repository. `scripts/tests/workflows.sh` refuses
  a computed secret.
- **The Git marks' call of git is hardened further** (RC-120-86); marks in an ordinary repository are
  unchanged.
- **Thousands of files at once keep the window responsive** (RC-120-88): putting them into the queue
  no longer looks at every earlier job for each new one, the queue window reads a long queue at most
  every 100 ms, and a folder synchronization finds a file's target folder at once.
  `scripts/perf.sh --cases` measures the queue (`perf queue-batch`).
- **A second window leaves the first one's transfers alone** (RC-120-90): a kept transfer names the
  process it runs in, and a window that starts takes over only those of an ended one, each by one
  window. Until now it showed the running ones as paused, and Cancel there deleted the file being
  written.
- **A kept change of a server file is not lost** (RC-120-90): when quitting cannot write its session
  file, or the next start cannot read it, the copy goes to `remote-edits/kept` and the status line
  names the folder; copies over the limit of 32 wait for a later start. The copies live in the data
  folder (mode 0700) instead of `$XDG_RUNTIME_DIR` or the temporary folder, so on Linux they outlive
  a logout.
- **Tab stays in the window that has the keyboard** (RC-120-85): iced runs a widget operation over
  every window in no fixed order, so with a job's question over its progress window Tab could walk
  the buttons behind it. The focus ring, the question which stop has it, and the fields that
  several windows show under one id now keep to one window (`DialogWindows::keyboard`,
  `Cards::of`); a window locked under another one gives its controls no key. A job's question opens
  with the ring on Skip, a failing file's on Retry.
- **Taking an update back keeps the database** (RC-120-91): the copy from before the update is
  written, synced and checked beside the database before the live files move, a step that fails
  puts them back, and a start never opens an empty database while the original is set aside. A
  second window opened while the first start of a new version still migrates the database no longer
  takes the update back. The updater's failed switch, failed start, timeout and failed roll-back
  have tests.
- **Moving, mirroring and adding to an archive lose no file** (RC-120-87):
  - A move whose source and target are one file over two connections, a linked folder or a second
    mount keeps it and reports `same_location`; "Overwrite" replaced the file with its copy and then
    removed it as the source. `rc-ops` asks the folders themselves (`same_place.rs`), only where a
    move replaces a file or merges a folder. One SFTP connection as its login and as root counts as
    one place.
  - Synchronize dirs leaves out a name that is a link or a special file on one side on both sides and
    counts it as skipped; a mirror proposed to delete the real folder opposite a link.
  - Adding to an archive replaces the entry of exactly the file's name; one that differs only in case
    stays.

## [0.43.0] - 2026-12-16

### Added

- **A password for the login script beside a key or the agent** (RC-120-76): an SSH connection that
  logs in with a key or the agent has the field "Password (script/sudo)" under its login script,
  shown when the script sends the connection's password or one is stored, else opened by a switch;
  encrypted in the vault, or taken from a secret source. A script that misses it makes the window
  ask when the connection opens, with "Store in the vault" or for that shell only
  (`secrets.provide_password`, `GuiOnly`; error `login_password_needed`). An MCP call asks nobody:
  its run fails with the new code `login_script_password_missing`.
- **Presets for an external compare tool** (RC-120-72, from public PR #51 by lightningdocfd, public
  issue #49): the protected setting `compare.external_preset` (Settings, Programs) starts
  FileMerge, Kaleidoscope, Beyond Compare or Araxis Merge for Compare by content, the overwrite
  question's Compare button and a row of Synchronize directories; `custom`, the default, is the
  program of `compare.external_tool`. The tool is looked for when a compare starts, at fixed places
  and never through `PATH`; one that is not installed is the new error `compare_tool_not_found`.
  Added to it: Beyond Compare, Araxis Merge and WinMerge on Windows, under Program Files as the
  machine's registry names it (WinMerge also where its installer recorded it); each system tries
  and offers its own tools only, and the program and argument fields are disabled while a tool is
  chosen.
- **Open folders from the command line** (RC-120-73, from public PR #52 by lightningdocfd, public
  issue #50): `rcommander <path>` starts the window with that folder in the active panel, or with the
  file's folder and the cursor on the file when it is listed (hidden files only when shown;
  selecting is best effort), whatever the panel showed before.
  `rcommander <left> <right>` shows the first path in the left panel and the second in the right
  one. A `file://` address works, an empty argument is skipped, a path that does not exist is
  logged and left alone, and a path named like a subcommand or `help` is written `./mcp` or after
  `--`. Nothing changes without a path, and no system setting is read or written. Added to it: the
  path is shown as typed (a mapped drive stays its letter, a junction or link its own name); the
  quote Windows leaves behind a last backslash is undone; a share is read on this machine also
  when the panel came back on a server or in an archive; beside a restored SSH shell the path gets
  a tab of its own; and a restart after an update or a lost graphics device leaves the paths out,
  so it brings back the folders as they were.
- **A server's files as root** (RC-120-78): an SSH connection has the option "Files as root (sudo)",
  off by default, with the path of `sftp-server` when it is in no usual place. The panel's files then
  go through `sudo` on a channel of the same session: `sudo -n` first, else the connection's password
  (the one of RC-120-76, asked for when missing), sent once over standard input after a prompt of our
  own. An overwritten file keeps its owner, group and mode. Such a tab carries a red shield; its menu
  and `panel.root_files` (palette) turn it to root and back, and a folder the login may not read
  offers "Open as root" in the status line, for this run or for the connection. Each failure has its
  code (`root_files_no_sudo`, `_not_allowed`, `_wrong_password`, `_needs_terminal`,
  `_no_sftp_server`, ...); the login user's files are never shown instead. MCP reads the option
  (`connections_root_files`) and can never switch it or a tab. The window asks before an agent reads
  root's files, once per connection and until rCommander closes or the option goes off, and before
  each call that writes there, whatever the rules say - also when they are open only in a tab behind
  another one, in an archive or in a waiting job (`root_files_ask`). Table `connection_root_files` (migration 0035).

- **The settings' pages and tabs in the command palette** (RC-120-79): a row for every tab of a page
  with tabs ("Settings: Appearance > Bars") and for every page without, made from the dialog's own
  lists; it opens exactly that place. The rows stand after all others.

### Changed

- **The settings in tabs, with a search** (RC-120-71): the long pages are split into tabs, and File
  lists and Viewer are pages of their own (they were tabs of Appearance; the git display and the
  sorting moved there from Folders). Each page comes back on its last tab, also after a restart.
  *Search settings* (Ctrl+F) finds a setting by its name, help, key or choices, opens its page and
  tab and frames the row. What opens the settings for something names its tab: column sets, the
  button bar's symbol size, a key for a workspace or an own command. The two options both labelled
  "Also network drives and shares" have labels of their own. No key, value or default changed.
- **A stored password is no longer tried as the login of a key or agent connection** (RC-120-76):
  it belongs to the login script there. A shared credential's password still logs in.
- **What a login script misses is named** (RC-120-76): the connection's password, a secret stored
  with the script, or the one-time code's seed (`login_script_totp_missing`), each with the place to
  enter it; saving a connection says so as well.

### Fixed

- **Ctrl+Ö in an SSH terminal shows that server's files** (RC-120-75): the panel showed whatever
  folder the tab had before. Now the files of the shell's own connection, in the folder the shell
  reported, else the start directory or the home; a folder the login user may not read (after
  `sudo -i`) gives the nearest one above it and a note in the status line
  (`TerminalChange::FolderRefused`). An OSC 7 report with the server's own host name counts.
- **A second server opens beside a running SSH terminal** (RC-120-77): its shell, its files or a
  quick connection came up unseen behind the terminal or took its place. They open in a new tab of
  the same panel once the server answered; a tab that shows a server's shell is named after its
  connection.
- **"Workspace at the start" offers the workspaces** (RC-120-79): the row in Settings, Folders, Start
  and tabs (`workspaces.on_start`) listed the terminal's shells and showed an empty value as "The
  first shell found". It lists "None" and the workspaces by name, and one deleted since says so; the
  switch in the workspaces' window follows a change made there.
- **Deleting the start workspace ends it** (RC-120-82): `workspaces.on_start` kept the number of a
  deleted workspace, and the next new one could get that number and come up at the start. The
  setting is now emptied with the delete, in one transaction.
- **The login script editor uses its width** (RC-120-76): a pattern, a text and the choice of a
  secret have a line of their own, and the "Add a step" buttons wrap.

- **The build cache stays off the system disk**: `scripts/lib/lock.sh` exported sccache's size
  without its directory, which made sccache ignore the configured one and fill `~/.cache/sccache`;
  it now exports `SCCACHE_DIR` beside it, where the build machine's shared directory exists.

## [0.42.0] - 2026-12-15

### Added

- **Row spacing in the file lists** (RC-120-64, from public PR #47 by jheaton141, public issue
  #45): the new setting `appearance.row_spacing` (a whole number of points, 0 to 12, default 0;
  Settings, Appearance, Panels and lists, "Extra row height (pt)") adds that much height to every
  row of both panels, in the full and the brief view. Paging, the wheel, the scroll bar, the
  context menu's place and the row's rename editor follow the taller row; the thumbnail tiles,
  the column header, the tree and the viewer keep their sizes. At 0 the lists draw as before.
  A display setting: no command, no MCP tool.
- **Inspector in the preview column** (RC-120-65, from public PR #48 by jheaton141, public issue
  #46): with the new setting `panels.preview_inspector` (off; Settings, Appearance, Panels and
  lists) the preview column shows two sections under the preview, General (name, kind, size,
  location, created, modified, accessed) and Permissions (owner, group, the mode as `rwx` and
  octal; the attribute flags on Windows), from what the panel already lists and with nothing more
  read. A click on a heading folds its section, as does `view.fold_preview_inspector` (MCP
  `view_fold_preview_inspector`, a palette row per section); the folds are kept across restarts in
  one database value, `dock.preview_inspector`. `view.toggle_preview_inspector` (MCP
  `view_preview_inspector`, a palette row) shows or hides the inspector for the session. No
  default keys.
- **The theme Slate** (RC-120-67, public issue #44): a new built-in theme, light and
  dark, each with its terminal colours: mid-grey slate lists on a darker window, or white lists on
  pale grey, with a strong blue cursor and a clear blue selection. The
  palette is our own. The cursor row's text, a marked name on every fill of a row and the accent on
  the cursor read at 4.5:1 or more. Fluent stays the default; `theme.list` and `theme.select`
  (MCP `theme_list`, `theme_select`) know `slate-light` and `slate-dark`.

### Changed

- **Dependencies at their newest versions** (RC-120-68): windows and windows-sys 0.101,
  sevenz-rust2 0.28, x11rb 0.14, wat, wit-component and wit-parser 0.264, every
  compatible update, Rust 1.100.1 and the pinned build tools and actions. The release candidates of
  `ssh-key`, `ssh-cipher` and `ssh-encoding` stay until `russh` takes the final versions, and
  pulldown-cmark stays at 0.12 with iced, whose Markdown preview draws with it.
  `scripts/check.sh --full` now warns, without failing, when a direct dependency has a newer major
  version (`scripts/outdated.sh`).

### Fixed

- **Menus as wide as their content** (RC-120-66): a menu of the menu bar was 280 pixels wide
  whatever stood in it, so long labels ran into their keys ("Alle Markierungen aufheben" into
  Ctrl+NumSubtract in German). A menu that shows keys - the menu bar's, the file list's own
  context menu, the queue's and the connection tree's - now measures its widest label and its
  widest key in the interface font and is that wide; at the window's right edge it moves left,
  and only in a window narrower than the menu a label ends in "...", with the whole text in its
  tooltip. In the drive menu and the tabs' popups a long name is shortened beside the free space,
  the path or the key instead of running under it, and the menu behind a button bar's `»` moves
  left at the window's edge instead of being cut there.
- **A shell started from the command line stays open on Windows** (RC-120-69): `cmd`,
  `powershell` or any other console program typed into the command line closed at once when
  rCommander itself had been started by its updater. The updater starts the new version with its
  standard handles on `NUL`, and the shell inherited them and read the end of its input. The
  command line now starts its console through Windows' shell, which hands no handles on. Enter
  still closes the window when the line ends, Shift+Enter keeps it open. Own commands, the button
  bar, the Start menu and internal associations start their programs the same way, so a button for
  `powershell` stays open too; a program that needs administrator rights now gets Windows' question
  instead of an error.
- **A question during a file operation lies in front of the progress window** (RC-120-70): when a
  copy asked right at its start, the conflict or error dialog could open behind the progress
  window, which had the keyboard. Both belonged to the main window only, and the progress window,
  made anew for each job, came up later. The question now belongs to the progress window, to
  another modal dialog that is open, or to the main window for a job in the background, and locks
  it while it is open. The main window leaves the taskbar for it and its taskbar button flashes
  until someone looks. On Linux and macOS the question keeps the keyboard over the progress
  window too.

## [0.41.0] - 2026-12-14

### Added

- **Breadcrumb path bar** (RC-120-61, from public PR #42 by jheaton141, public issue #39): with
  the new setting `panels.path_breadcrumbs` (off, Settings, Appearance, Panels and lists) each
  panel's path header shows its folders as buttons separated by `›`, and under them the folder's
  item count and the volume's free space ("6 items, 15 GiB available"), or the count alone when
  the line is narrow. A click on a folder goes there, a click on the empty rest of the row opens
  the path prompt, and a path too long for the panel is cut at its start by `…`, which goes to
  the nearest folder that was cut; a last name that still does not fit is shortened in the
  middle. The count is what the panel lists (hidden files only when they are shown), the free
  space what the drive line shows; nothing is read for either. The buttons are for the pointer,
  the keyboard keeps the path prompt. A display setting: no command, no MCP tool.
- **A disconnect button on a share in the favorites column** (RC-120-62, from public PR #41 by
  jheaton141, public issue #38): with `panels.favorites_sections` on, a share in the Shares
  section has a button at the right of its row, tooltip "Disconnect". On macOS it disconnects the
  share at once (`drives.unmap_network` without force): a share in use stays, and the error shows
  in the status line of the panel that was active. **On Windows it does not disconnect by
  itself**, because disconnecting there also forgets the drive for the next sign-in: it opens the
  drive menu's "Disconnect network drive" dialog with that share chosen, which says so and asks
  (our change to the pull request). The button is drawn only where the platform maps network
  drives (Windows and macOS) and is for the pointer; no new command, key, text or MCP tool.
- **Fold and move the sections of the favorites column** (RC-120-63, from public PR #43 by
  jheaton141, public issue #40): with `panels.favorites_sections` on, a click on a section's
  heading folds or unfolds it, and a heading held for 0.4 s is lifted and dropped on another
  heading, whose place it takes. The commands `view.favorites_fold` and `view.favorites_move`
  (class Read, no default key) do the same for a section named: the MCP tools
  `view_favorites_fold` and `view_favorites_move`, and in the command palette a row per section
  that folds it and one that moves it to the end. The folds and the order are one database value,
  `drive_bar.favorites_sections`, no setting: read once, off the window's thread; a value that
  could not be read is never written over. Two running instances: the last to write wins.

### Changed

- Dependencies before 0.41.0, all semver-compatible (`cargo update`, 6 packages): `autocfg`
  1.5.2, `pxfm` 0.2.2, `rmcp` and `rmcp-macros` 3.14.0, `swash` 0.2.11, `trash` 5.4.2;
  `read-fonts` and `skrifa` leave the lock file with `swash` 0.2.11. `cargo deny check` is clean.
- **Worktrees share sccache's entries** (RC-120-59, development only): `scripts/lib/lock.sh`
  sets `SCCACHE_BASEDIRS` to the checkout, so its path is no longer part of a crate's cache key,
  and `SCCACHE_BASEDIRS_VERBATIM_ENV_DEPS` to `CARGO_MANIFEST_DIR,CARGO_MANIFEST_PATH`, so a
  crate that reads its own directory stays an entry per checkout. A second worktree's first
  build of the workspace: 1189 hits of 1197 instead of 911, 3:56 min instead of 5:24.
- **Three build slots instead of one build lock** (RC-120-58, development only): a heavy
  script or `scripts/cargo.sh` takes the first free of `RC_BUILD_SLOTS` slots (default 3,
  `/tmp/rc-build.lock`, `/tmp/rc-build-2.lock`, `/tmp/rc-build-3.lock`) and waits only when all
  are taken, so three checkouts build side by side. Slot 1 is the old lock file: a checkout that
  still has the one-lock `scripts/lib/lock.sh` shares it. The defaults follow a measurement
  (a cold workspace build holds 5 to 6 GiB and is as fast with 8 jobs as with 16): `RC_JOBS` 12,
  never more than the machine's cores, and `RC_CLIPPY_JOBS` 4. `scripts/session-state.sh` shows
  every slot. `RC_TARGETS=<folder> scripts/worktree.sh new` links a worktree's `target` to
  `<folder>/<name>` on another disk, and `finish` removes it.

### Fixed

- **A downloaded update is installed after the first ten minutes too** (RC-120-60): the clean-up
  ten minutes after the start removed every archive in the update's download folder once the
  last update was proven - the one of the version offered now as well, which the background
  check had just fetched. The page went on saying "Downloaded and checked", "Install and
  restart" was refused without a word on the page, and "installs when you quit" installed
  nothing; only a click soon after a restart worked. The clean-up now keeps the offered
  version's download, and "Install and restart" on a download whose file is gone fetches it
  again and installs it.
- The Homebrew cask names its macOS floor as `depends_on macos: :big_sur`, the form current
  Homebrew asks for, so `brew install` no longer warns that the string comparison format is
  deprecated (RC-120-55, from public PR #37 by jheaton141, public issue #36). The meaning is
  unchanged, Big Sur or newer; the tap gets the line with the next release.
- **A connection's "Opens as: Terminal" is followed** (RC-120-56, public issue #35): the value
  was stored and shown but never read, so every server opened as files. Now the entry of an SSH
  connection set to Terminal starts a shell on the server (`terminal.open_ssh`) in the drive bar,
  the drive menu (Alt+F1, Alt+F2) and the favorites column, and Enter or a double click in the
  connection manager does what its "Terminal" button does. An entry picked again shows the shell
  its tab already runs on that server instead of starting a second one. `drives.list` (MCP
  `drives_list`) marks such a server with `terminal: true`; `panel.change_drive` still shows a
  server's files, as "Open in panel" does. **Changed behaviour for existing connections:** every
  SSH connection already saved with "Opens as: Terminal" now opens as a terminal - above all the
  ones a server inventory created for hosts with the protocol `ssh`, which opened as files until
  now. Set "Opens as" to Files in the connection to keep the files.

## [0.40.0] - 2026-12-13

### Added

- `file:///<absolute path>` and `file://localhost/<absolute path>` name a place on this machine
  wherever a location is read - the path bar, `cd`, `panel.navigate`, `panel.list_dir`,
  `files.stat`, the file reads, and the sources and target of `ops.copy`, `ops.move`,
  `ops.mkdir` and `ops.delete` - also from inside an archive, from a server and from a device,
  where a plain path stays there (RC-120-51, public issue #31). Input only: `%XX` is decoded once,
  on Windows `file:///C:/data` is `C:\data`; another host, a relative path, a raw `?` or `#` and
  bytes that are no UTF-8 fail with `invalid_params`. Over MCP the network gate, the panel gate,
  the read and the write guard and the question about a server judge the place the location
  names, and a question shows it with its escapes undone.
- Packer plugins, reading (RC-120-40): plugin contract `0.7.0` adds the world `packer-plugin`
  with `entry-sinks` and `pack-sources`; an archive of a format an installed packer claims
  (`[match]`, after the built-in formats) opens in a panel, by Enter and in the unpack and test
  jobs through the archive backend, its names, sizes and counts judged by the code a zip goes
  through; bulk calls run against an idle deadline; `plugin new --type packer` scaffolds an `ar`
  packer, and conformance asks `packer_empty_archive`. Packing, adding and deleting through a
  plugin exist in the host and are not wired into the jobs yet.
- **Standard folders in the favorites column and the drive menu** (RC-120-53, from public PR #32
  by jheaton141): with the new setting
  `panels.favorites_places` (off, Settings, Appearance) both start with a Favorites heading and
  the folders that exist among Home, Desktop, Documents, Downloads and Applications (macOS) or
  Pictures, Music and Videos. A click shows the folder in the active panel, also from inside an
  archive or on a server, and the folder the panel shows is marked in the column; the drive menu
  (Alt+F1, Alt+F2) takes them with the arrows, Enter and letters, the column's rows are for the
  pointer as its drive rows are. The folders are looked up at the first key or click, never at
  the start.
- **Sections in the favorites column** (RC-120-54, from public PR #34 by jheaton141): with the
  new setting `panels.favorites_sections` (off,
  Settings, Appearance) the column lists Favorites (the standard folders, when that setting is
  on), Devices, Connections and Shares under plain names: the volume's own name, "Computer" for
  the root, "Home" for the home folder, and a network share under its server with its free
  space. The rows are for the pointer, as the drive rows are; the drive menu (Alt+F1, Alt+F2)
  keeps its groups for the keyboard.

### Changed

- Dependencies before 0.40.0, all semver-compatible (`cargo update`, 22 packages): `aws-lc-rs`
  1.20.0, `aws-lc-sys` 0.48.0, `indexmap` 2.15.0, `lzma-rust2` 0.26.1, `mio` 1.2.6, `ml-kem`
  0.3.8, `module-lattice` 0.2.7, `moxcms` 0.8.2, `ppmd-rust` 1.6.0, `pxfm` 0.2.1, `relative-path`
  2.1.0, `roxmltree` 0.21.3, `rustls` 0.23.49, `similar` 3.3.0, `socket2` 0.6.7, `tokio` 1.54.2,
  `tracing-attributes` 0.1.32, `tracing-core` 0.1.37 and the four `wit-bindgen` crates 0.64.1;
  `fs_extra` leaves the lockfile. `cargo deny check` clean, the licence files regenerated.
- The thumbnails view loads its tiles by the machine's cores instead of two at a time - the cores
  but one, eight at most -, the tiles on screen before the line below, and hands a new tile to the
  window before it writes it to the disk cache (RC-120-48). What the loads hold together is
  bounded apart from their number: 64 MiB of files read whole, 256 MiB of decoders' working
  memory, Explorer's handlers two at a time as before. `scripts/perf.sh --thumbnails` splits the
  first screen into the disk cache's lookups, reading, decoding, scaling and the disk cache's
  writes, and the memory's rise into its parts; `RC_PERF_THUMBS_AT_ONCE` sets its loads at once.
  Measured under WSL2 with 32 cores, eight loads at once, 24 MP JPEGs without an embedded preview
  (`docs/performance.md`): the first screen of 2 000 photos in 656.7 ms instead of 2 573.8 ms, of
  5 000 in 629.5 ms instead of 2 572.8 ms; the memory rises by 313 and 342 MiB instead of 115 and
  171 MiB while the folder is first opened, the budget the owner set for it. Four loads at once
  take 1 099 ms. Not measured on Windows.

### Fixed

- The release chain's `--resume` after a red public CI on an unchanged tree - a job without a
  runner, an aborted run - starts the public CI again instead of reading the old result
  (RC-120-50): `public-ci-start` runs again when the run it started is red or left no result, and
  `scripts/public-ci.sh` waits for a run of that tree still going or green, one started again
  with `gh run rerun --failed` included, without a new export.

## [0.39.0] - 2026-12-11

### Added

- Measurement cases for `scripts/perf.sh --cases` (RC-100-88, RC-100-90, RC-080-70): the folder
  tree's levels on a wide folder and `/proc` (`perf tree`), a column set of 8 columns against the
  full view on 10 000 entries (`perf column-sets`) and the longest flush of a listing of 500 000
  entries (`perf listing-flush`), tables in `lists.md`; and the test of the status bar's
  "Forwards: n" with its tooltip (RC-110-03).
- `scripts/perf.sh` measures four more cases (RC-110-05, RC-100-93, RC-100-98, RC-100-12): 1 MiB
  added to a 2-GiB zip against `cp`, a 1-GiB zip of 100 000 entries searched by name alone and
  beside a folder, duplicates by size and the disk usage of 100 000 files, and with `--plugins` the
  bundled JSON and CSV viewers on 100 MiB, compiled with and without the cache; the tables wait in
  `docs/performance.md`.
- `scripts/perf.sh --thumbnails`, `--copy` and `--watch` (RC-100-89, RC-110-65, RC-110-02): a
  folder of 2 000 large JPEGs loaded as the thumbnails view loads them, the system copy against the
  stream in MB/s, the watcher's new-file and burst times; `--plugins` lists every component's size
  and also times the Python, SQL, Makefile and server configuration viewers (RC-100-81); the
  `--check` budgets for idle memory and start are set from their measurement (RC-080-04).
- Eleven screenshot scenes (RC-100-88, RC-100-89, RC-100-90, RC-100-94, RC-100-97, RC-100-98,
  RC-110-01, RC-110-03, RC-110-04, RC-110-05, RC-010-17): `tree`, `thumbnails`, `column-sets`,
  `git-status`, `disk-usage`, `compare-edit`, `copy-mask`, `archive-add`, `remote-edit`,
  `ssh-jump` and `settings-fonts`; the `--screenshots` run draws real JPEG photos, makes a git
  repository with an isolated `git`, adds a jump host with two port forwards, keeps thumbnails out
  of the cache folder, and knows the steps `input` and `open: remote_edits`.

### Changed

- Dependencies before 0.39.0, all semver-compatible (`cargo update`, 5 packages): `ab_glyph`
  0.2.33, `cc` 1.14.0, `find-msvc-tools` 0.1.18, `keccak` 0.2.3, `owned_ttf_parser` 0.25.3;
  `cargo deny check` clean.
- The forward's throughput test compares like with like (RC-120-46): the forward and the bare
  channel run the same client (generated bytes, checksums both ways, verified), three times each,
  alternately, the best runs compared; the listener's copy buffer is unchanged, its size measured
  to make no difference.
- The English texts read through once more, errors and setting help first (RC-110-86): 221 of
  4044 texts in plainer English ("already exists", "is not a", "is not valid" for "does not
  fit", "Settings, Plugins" as every settings path, "uses" for a theme), the translations brought
  along where they shared the fault or the meaning moved.
- Duplicates by size ask their files' identities 32 at a time, in walk order, instead of one
  after the other (RC-120-45); hard links still are no copies.
- A long listing's flushes sort, merge and build the panel's next listing on the blocking pool;
  the state lock only swaps it in, cursor, selection and counted sizes kept (RC-120-44).

### Fixed

- Pause and Resume in the queue window take every selected job, not the cursor's alone
  (RC-120-49): after Ctrl+A and Resume in a paused queue only the first job ran, and the rest stayed
  paused once it was done. The P key does the same: Resume while a selected job is paused.
- The bundled JSON viewer (0.3.4) opens files up to its 256 MiB limit (RC-120-47): its manifest
  declares 1.6e10 fuel, where the host's default 2e9 ended near 42 MiB, and its lexer takes the
  inside of strings and runs of blanks from the window in memory rather than a byte at a time.
- The next update of an archive removes every unfinished `.<name>.<job>.rcpart` an earlier run
  left beside it, whatever its job number, not only the one under its own (RC-110-05).
- The bundled SQL viewer (0.1.3) and CSV viewer (0.1.5) open files up to their 256 MiB limit
  (RC-100-81, RC-100-12): measured with `scripts/perf.sh --plugins`, the host's default 2e9 fuel
  ended near 27 MiB for a SQL script and near 220 MiB for a CSV file; their manifests declare
  2.6e10 and 4e9.

## [0.38.0] - 2026-12-10

### Added

- **Favorites and preview columns beside the panels** (RC-120-39, from public PR #27 by
  jheaton141): the drive menu's entries as a column left of the panels (a click shows the entry
  in the active panel, its current drive marked) and Quick View docked in a column right of them,
  following the active panel's cursor. Settings `panels.favorites_column` and
  `panels.preview_column` (off, Settings, Lists) say which stand at the start;
  `view.toggle_favorites_column` and `view.toggle_preview_column` (View menu, palette; MCP
  `view_favorites_column`, `view_preview_column`, with an optional `shown`) show or hide one for
  the session. The preview column reads nothing before the first key or click, shows nothing for
  a terminal or tree panel, and makes way for Ctrl+Q, which stays Quick View in the other panel
  as in Total Commander. Shift+Tab gives it Quick View's keys while it shows a file (after the
  separate tree); Escape, Tab or a click give them back. A window too narrow for the panels' least
  width hides the preview column first, then the favorites column.

### Changed

- **`check.sh --full` runs the Windows lane beside the tests by default** (RC-120-36): measured
  after a change in `rc-engine`, 288 s instead of 536 s, with at least 27 GiB free; below
  `RC_MIN_FREE_MB` it still waits for the tests, and `RC_CHECK_WINDOWS=serial` keeps the old order.
- `scripts/testlist.sh --since` is a test on Windows only, as `--smoke` (RC-110-89, owner
  2026-12-10): a release's test list leaves out the acceptance boxes of Linux and macOS and says
  how many.
- Semver-compatible updates before 0.38.0 (`cargo update`): ahash 0.8.17, cpufeatures 0.3.2,
  serial2 0.2.40, siphasher 1.0.5.
- CI: `taiki-e/install-action` 2.90.16 in the tests cache, `ci.yml`, `fuzz.yml` and `release.yml`
  (public PR #28, Dependabot).
- Live servers: the SFTP container on `alpine` 3.25.0 (public PR #29, Dependabot).
- `p521` 0.14.1 (`cargo update`), for RUSTSEC-2026-0662. 0.37.0 was not affected: it already
  resolves `ecdsa` 0.17.1, which the advisory names as the fix on `p521` 0.14.0; the audit flags
  the `p521` version alone. Every CI run's `cargo deny` was red from it.
- `scripts/testlist.sh --smoke` is a test on Windows only (RC-110-89, owner 2026-12-10): the smoke
  list leaves out the acceptance boxes of Linux and macOS, and `--apply` never ticks one under an
  area's smoke tick. The 21 such boxes the Windows smoke after 0.31.0 had ticked are open again.

### Fixed

- Dialog windows fitted to their content (Copy, New folder, ...) no longer show a scroll bar for
  the fraction of a pixel the system rounds away: the height is rounded up to whole screen pixels
  and any shortfall grows the window; at a Windows text size above 100 % such a window is no
  longer that much too tall. The lists of the connection manager, workspaces, associations,
  button bars, own commands, start menu, file filter and symbol picker keep their rows inside the
  frame's border instead of drawing over it (RC-120-43).
- `RC_NO_SCCACHE=1` switches sccache off even where `~/.cargo/config.toml` sets
  `build.rustc-wrapper` (RC-120-36): `scripts/lib/lock.sh` exports an empty `RUSTC_WRAPPER`,
  which cargo reads as no wrapper.

## [0.37.0] - 2026-12-09

### Added

- **Revoke a plugin's signing key or withdraw a version on the Plugins page** (RC-120-25):
  "Revoke key..." for a key the person confirmed and "Withdraw version..." for the version that
  runs, each after a question on the page (Enter answers, Escape cancels); engine commands
  `plugins.revoke_key` (by fingerprint, `plugin_key_not_found` for an unknown one) and
  `plugins.revoke_digest` (an installed version, by its content digest, with an optional
  reason), both `GuiOnly` and omitted from MCP. The state file follows at once and
  `PluginsChanged` unloads the plugin; it stays listed with `plugin_key_revoked` or
  `plugin_digest_revoked`, does not load after a restart, and a revoked key is not trusted again
  by a later install. `plugins.list` names a confirmed key (`key_confirmed`).

### Changed

- Dependencies before 0.37.0, all semver-compatible (`cargo update`, 9 packages): `ecdsa` 0.17.1,
  `hybrid-array` 0.4.16, `hyper-util` 0.1.22, `ml-dsa` 0.1.3, `rmcp` 3.13.0 (with `rmcp-macros`),
  `system-configuration` 0.8.0 and `windows-registry` 0.101.0 (with `windows-result` and
  `windows-strings` 0.101.0); `cargo deny check` clean.
- **Every dialog window as large as its content, at most the screen** (RC-120-23): a window
  that is a form alone (copy, new folder, delete, properties, quick connect, pack, ...) takes its
  content's height at each opening and whenever it changes, its body in a scrolling area; a
  window with a list and a form (settings, connections, workspaces, own commands, associations,
  button bars) opens at its first height each time and grows until the form no longer scrolls
  (`theme::form_area`), the list taking the rest; on Windows a fitted window stays on its
  monitor's work area (`platform::dialog_window::keep_on_screen`).
- **The bundled plugins' scaffold from one crate, `crates/rc-plugin-kit`** (RC-120-29): the
  viewer world's shapes (`types`), the windowed line reader, the line index (generic over the
  lexer state), the UTF-8 text writer and, behind `test-support`, the tests' source and sink -
  until now byte-identical copies in up to 25 plugins. MIT, builds for wasm32; 24 plugins take
  their types from it, 10 the reader, 16 the line index, 3 the writer, 15 the test support;
  copies that differ stay in their plugin. The WIT glue around each plugin's binding - the handle
  over a source, the sink, the open document and the conversions to and from the WIT twins - is
  one macro, `viewer_guest!`, in 24 plugins (the diff viewer keeps its own `Source` and glue);
  their `src/guest.rs` keeps `generate!` and the `Guest` impl. The SDK templates keep their own
  types; `scripts/check-sdk-templates.sh` refuses a template that names the crate or carries a
  shape it lacks. No plugin changes its behaviour.

- **Bash guard and preflight close the audit's gaps** (RC-120-35): the guard reads past shell
  keywords (`if ...; then cargo build`, `do`, `{`, `!`, `function`), refuses bare `cargo rustc`,
  `rustdoc`, `fix`, `install`, `fuzz`, `llvm-cov` and `miri` (their subcommands that compile
  nothing and `cargo install --list` stay free) and any pipe after a test or check run, `tee` and
  `less` included; `scripts/cargo.sh` keeps a leading `+toolchain` first (tested). The jq hooks
  refuse with exit 2 when jq is missing instead of passing. The preflight lints the workflows
  with `actionlint` (pinned 1.7.12; a skip without it, a failure under `--full`), shellchecks the
  shipped `crates/rc-term/src/integration/bash.sh`, and its migration pins
  (`scripts/migration-pin.sh --check`) also hold every pin line of `development` unchanged, so a
  migration changed together with its pin fails.
- **Cheaper sorts, MCP answers and list views** (RC-120-28, audit 0.36): `panel.sort` copies
  and sorts a listing of 10 000 entries or more in `spawn_blocking`, and a sort chosen while a
  listing ran is applied before the state lock; the update hand-over's disk probes and the git
  `PATH` search leave the async workers. The MCP mask takes one snapshot of the known secrets
  per answer (`Engine::secret_scrubber`, copy-on-write) instead of a lock per string and masks
  each key once; the audit log holds the call's arguments itself and copies them only for a
  call that runs and is logged - masking stays the last step, before the cut. A text that fits
  its column allocates nothing (`theme::ellipsis`), the theme editor's looks are no longer kept
  with every look (`themes::preview_look`), and the queue window lays down lanes and row heights
  with its entries. `scripts/perf.sh --cases` measures folder changes in a git tree against one
  settings read (whether settings want a cache) and `list_dir` over MCP; the numbers are open.

- **Less public surface: test-only and file-local items lowered** (RC-120-34): `rc-engine`'s
  `can_redo`, `tree_chain` and `unsaved_remote_edits`, `rc-db`'s `jump_users` and `rc-cert`'s
  `peek_tag` exist in test builds only; ten crate-root re-exports of `rc-engine` without an
  outside user are gone and its `sessions` and `session_lock` modules are private; twelve
  constants of `rc-remote` and `rc-vfs` and `rc-term`'s `default_env`, which only their own file
  reads, are private.
  `rc-vault` no longer depends on `tracing`, `rc-plugin-host` drops the unused feature
  `dev-plugin-key` (the development key stays a root in debug builds only), and the Office
  plugin's tests take the workspace's `zip`. No behaviour changes.

- **Duplicates in rc-db and rc-plugin-host gone, coupled limits defined once** (RC-120-32): the
  hotlist and the Start menu share one tree store (`rc-db` `tree.rs`: cycle and depth checks,
  move, delete; the hotlist's level queries now use their index), column sets and workspaces one
  reorder, the connection tree one name check, login scripts and inventory sources one secret
  slot (`seal_into_row`, the associated data unchanged); every plugin world runs its calls
  through one wrapper (`rc-plugin-host` `calls.rs`: suspension, record, wall clock). Seven
  coupled limits come from the lower crate, `rc_vfs` exports the archive time helpers and the
  Windows build number. No migration, no behaviour change.

- **GUI helpers instead of copies, second pass** (RC-120-31): the associations', own commands',
  workspaces' and button bars' windows draw their frame - list and form 2:3, the note in the row
  of buttons - with `theme::layout`'s editor frame, and the forms their lines, indented lines,
  choices and small buttons with its form helpers; one `field_walk::KeyAction` drives the keys of
  those windows and the symbol picker, one `list_window::step_among` their cursor and the host
  keys'; saving a connection or a credential, the MCP class's title, the bars' small text and
  tooltip, the settings' swatch and the palette's sort are each one. The tests share one `chord`
  and one `Entry` fixture (`app::harness`), and the i18n test also finds an `error.*` text whose
  code is gone. Nothing changes on screen.

- **A faster `scripts/check.sh --full`** (RC-120-36): the fuzz stage is `fuzz-check`
  (`scripts/fuzz.sh --check`, `cargo fuzz check` with a run's flags - no release build,
  sanitizer or links; the full build stays the nightly run's); the preflight runs as a lane beside
  clippy and the tests, and `RC_CHECK_WINDOWS=parallel` runs the Windows lane beside the tests
  while `RC_MIN_FREE_MB` is available (default `serial`); one summary in the stages' order with
  the wall time and the lowest `MemAvailable` (`scripts/lib/stages.sh`). rc-mcp's seven and
  rc-db's two integration test binaries are one each (`tests/mcp/`, `tests/db/`), every test
  kept. `scripts/nightly.sh` runs the 22 ignored tests a machine can run alone (the plugins'
  100 MiB documents, rc-ops' 7-Zip and GNU tar round trips where both are installed) in
  `release-test`; `scripts/coverage.sh` removes `target/llvm-cov-target` after its report; the
  release's Linux package takes the plugins the Windows package built.

- **One version rule, the scripts' repeated logic in `scripts/lib/`** (RC-120-38): `X.Y.Z` or
  `X.Y.Z-beta.N` (`lib/release-tag.sh`) is the only version form everywhere - `set-version.sh`,
  which took any suffix, the packaging and release scripts, which took three different ones, and
  the workflows `package-channels.yml` and `packages-repo.yml` through the new
  `scripts/release-channels.sh tags [--stable]`; test `scripts/tests/release-tag.sh` runs a
  pre-release against every caller. `lib/common.sh` holds the `--help` from the header, the log
  directory (`rc_log_dir`), the main checkout and the wiki seen from a worktree; `RC_WIKI` is the
  one name of the wiki checkout (`RC_WIKI_DIR` an alias until 0.38). `lib/page_io.py` and
  `lib/public_exclude.py` end the generators' and the export guards' copies. `scripts/README.md`
  names the missing options and tests, `AGENTS.md` the `release` skill, the `wave` skill points
  to `AGENTS.md` for the lock rules, `docs/plugins.md` marks rDownloader's plugin bump and
  release-notes scripts as not taken.

- **Fewer round trips per file on servers and in archives** (RC-120-27): an SFTP read opens
  beside its look at the path instead of after it; a copied file's time and rights go in one
  `SETSTAT` without a look first (`Vfs::set_mtime_and_attributes`); a permanent delete on SFTP
  and a server folder's removal take a folder's files 16 at once, failures and counts in the
  order of one at a time; an unpacking looks at each target once; an unpacking and the archive
  search hold the archive file's look for a second (`ArchiveFs::holding_stamp`); an archive
  stream is read 256 KiB at a time, zstd buffered once; a local open is one hop into the
  blocking pool. `scripts/perf.sh --sftp` measures 10 000 small files to and from the SFTP
  container and their delete; the SFTP testkit counts its requests (`SftpRequests`).

- **CI: tokens and secrets held tighter, duplicate jobs merged** (RC-120-37): every checkout of
  the workflows drops its token (`persist-credentials: false`) but the Homebrew tap's and the
  Scoop bucket's, whose deploy key pushes; the release's gates get `HAS_KEY`
  (`secrets.X != ''`) instead of the secret. `.github/workflows/package.yml` is the one package
  job, called by `ci.yml` and `release.yml`; the Homebrew, Scoop and winget channels are one
  matrix job. `scripts/check.sh --stage <name>` runs one stage, and `ci.yml` runs clippy, the
  tests and wasm32's clippy through it. `live.yml`'s SFTP suite no longer restores the test
  profile's cache, Dependabot proposes the SFTP server image's updates, the fuzz schedule's
  comment names its real day, and `scripts/tests/workflows.sh` holds the rules.

- **Duplicates in the engine and the I/O crates gone** (RC-120-33): `rc_vfs::Entry::new(name,
  kind)` with every other field empty replaces the nine-field literal at 42 places, a caller
  setting only what differs; `VfsError::io_inner` finds a backend's own failure, which
  `FtpError::from_vfs` and `SftpError::from_vfs` share, and the FTP and SFTP tree removal reads
  one listing; `rc-ops` reads to the end in one `Runner::read_all` (read-back, resumed prefix,
  archive test). In `rc-engine` one `plugin_base_options` gives every plugin its log, health and
  settings, one `text` module holds the name and field rules, `unquote`, `own_name` and the
  Win32 `wide` buffer, `stored_rows` the column sets' and workspaces' name-taken error and
  unreadable-row warning; the archive jobs share their prelude, four commands one read of
  directory and cursor, the server tests `test_support::connection_with_password`. No behaviour
  changes.

### Fixed
- **Review before 0.37.0** (RC-120-24, RC-120-25, RC-120-27, RC-120-28): an MCP guard refuses a
  file on a share no mapped drive reaches (`network_path`) instead of reading it unjudged - it
  never opens such a share, so it could not tell a copy of the database there by its content; a
  code run's audit row masks its program and input before cutting them; the revoke and withdraw
  texts say that a document already open keeps its session; a retry in an SFTP delete batch
  removes the batch's later files again instead of reporting their old errors; a refused change
  of rights is no longer hidden behind an SFTP time outside 1970 to 2106.

- **Audit 0.36: archives, sizes from the wire, silent failures** (RC-120-26): a 7z whose start
  header states a next header over the decoder memory limit is `archive_damaged` before a byte
  of it is read (fixture and fuzz seed `header-size.7z`); sums of sizes a backend or server
  states saturate (walk, folder sizes, unpack and pack totals, done counts); `login_scripts()`
  reads one snapshot; update and plugin signatures are checked with `verify_strict`; a time or
  rights the target refuses is listed once per job as `attributes_not_kept` (an unsupported one
  not), and a job whose only failures are such notes names them in the status line instead of
  "files failed"; a database error is no longer taken for a missing connection of a workspace;
  the session file not written after a remote-edit upload, and an SFTP upload's refused rights,
  warn; the Themes tab says when the stored WSL themes do not read before a pick replaces them.

- **Tighter limits for agents** (RC-120-24): `settings_set` over MCP refuses
  `terminal.osc52_copy`, `terminal.osc52_remote` and `terminal.paste_image` (the window still
  switches them); MCP's early look at a connection's endpoint sees a new jump host
  (`rc_db::moves_endpoint`); the write guard reads `rc_update::install::GUARDED_NAMES`; the UNC
  gate judges entry names too (`names`, `new_names`, `entries`, `file_name`, `target_name`) and
  a contract test holds every text argument of every tool to a path, a name or a reasoned
  exception; the guards never open a path on another machine to resolve it (a name built from a
  mask or a `.crc` file reached Windows' sign-in to that server before the command refused it);
  an own command's placeholders and an association's `%T` read only the pinned folders
  (`panel_changed`); `files_set_attributes` without paths judges the selection it takes; the
  settings exchange and Total Commander's import keep the hotlist's 8 KiB place limit; the three
  connection imports share one step (`Engine::import_group`); an unreadable stored hotlist place
  is logged (RC-120-26).

- **One keyboard for every drawn menu, the arrows wrap at the end** (RC-120-30): the file list's
  context menu, the drive menu and a drive's context menu, a bar's menus, the queue's menu, a
  theme's menu, the connection tree's menu and the tabs' popups share `app/popup.rs` (`Menu`,
  `card`, `layer`): Down on the last entry goes to the first and Up on the first to the last, as
  in Total Commander, past greyed-out entries and headings; a right click beside any of them
  closes it (the tabs' popups did not). The rule is in `docs/design.md` (Keyboard first).
  `theme::bounds::of` replaces two identical widget operations.

## [0.36.0] - 2026-12-09

### Changed

- Dependencies before 0.36.0, all semver-compatible (`cargo update`, 10 packages): `jiff` 1.1.1
  (with `jiff-core`, `jiff-static`), `ml-kem` 0.3.7, `module-lattice` 0.2.6, `rand` 0.10.5,
  `serde` 1.0.230 (with `serde_core`, `serde_derive`) and `unicode-segmentation` 1.14.0; `ml-kem`
  is russh's key exchange, verified against the live servers (RC-110-69).

- **SVG viewer on resvg 0.51** (RC-120-17, plugin 0.1.9): `linearRGB` gradients and masks,
  `pathLength` and `<symbol>` sizes as the specification asks; filters drawn by filtra. The plugin
  brings its own font resolver (the bundled Lato, no fontdb); the pixel budget asks filtra for the
  buffers it plans (`filtra::Plan`) and counts a kernel's scratch, an `feImage`'s content in its
  own canvas. fontdb leaves the lock.
- **PDF viewer on hayro 0.10** (RC-120-18, plugin 0.1.1): malformed files handled better, no
  stack overflow on deeply nested colour spaces, functions, patterns and Type 3 glyphs; the
  device takes the group's isolated and knockout flags.

### Fixed

- **A running connection test shows** (RC-120-20): Test connection in the connection manager
  turns a circle and writes *Testing the connection...* under the form (`theme::spinner`, a
  canvas that asks for its own frames) and waits for its answer before it can be
  pressed again; before, nothing showed until the server answered or its timeouts ran out.
- **Multi-rename labels no longer cover their fields** (RC-120-21): the label column is as wide
  as its longest label in the language shown (at least 150), and a label wraps by word; the
  German ones ran over their fields.
- **The workspaces window opens large enough** (RC-120-22): 1100 x 780 at its first opening, so
  a workspace with one tab a panel fits without scrolling; a size it was left at stays. On
  Windows a dialog window larger than the work area of the monitor it lies on shrinks to it.

## [0.35.0] - 2026-12-08

### Added

- **Counted folders sort by their size** (RC-120-16): sorted by size, the folders Alt+Shift+Enter
  or Space counted take their place by what was counted as each batch of sizes lands, the cursor
  on its entry; a folder not counted yet sorts as smaller than every counted one. Before, folders
  stayed in name order under a size sort.

### Fixed

- **A file whose name leaves no room for `.rcpart` copies** (RC-120-12): a name of 249 to 255
  bytes made its part file longer than NAME_MAX, so it could not be copied to, from or between
  disks and servers. Such a part file (and a packing or system copy's hidden name) keeps the
  name's start and a hash of the whole name; a name that fits keeps its part file as before.
- **FTP never replaces a file that arrived during an upload** (RC-120-13): the finished part file
  took its name with `RNTO`, which vsftpd, ProFTPD and pure-ftpd let replace a file another
  client put there meanwhile. A free target is now looked at first and the copy ends with
  `already_exists`.
- **The new folder and delete windows are as high as their content** (RC-120-15): F7, Shift+F4,
  F8 and Shift+F8 in windows of their own no longer open with empty space under the buttons
  when their window was once made larger.

### Changed

- Dependencies before 0.35.0, all semver-compatible (`cargo update`, 5 packages):
  `calloop-wayland-source` 0.4.2, `combine` 4.6.10, `ml-kem` 0.3.6, `module-lattice` 0.2.5 and
  `schannel` 0.1.31; `ml-kem` is russh's key exchange, verified against the live servers
  (RC-110-69).
- The command line's unreachable SFTP branch, which handed a line to "Run command", is gone
  (RC-120-14); the line stays local only, "Run command" stays in the connection manager.

## [0.34.0] - 2026-12-08

### Added

- **F7 offers a file's name without its extension** (RC-120-11): on `README.md` the new folder
  dialog starts with `README`, a folder's name stays whole. New setting
  `mkdir.prefill_without_extension` (Settings, Transfers, on); it acts while
  `mkdir.prefill_cursor_name` is on.
- **MCP Code Mode** (RC-120-10, ADR 0005): with the protected setting `mcp.code_mode` on (off by
  default, the settings dialog only), `code_execute` runs one JavaScript program in QuickJS
  (`rquickjs`) that calls the read tools itself with `await rc.call(tool, args)` - each call
  through the server's own gate, guards, mask and audit log - and answers only its result;
  `code_api` lists the read tools with compact signatures. Stage 1 reads only
  (`code_mode_read_only`); limits 10 s, 500 calls, 1 MiB result, 64 MiB memory, 64 KiB code
  (`code_limit_*`, `code_error` with the line). The tool snapshot `crates/rc-mcp/tests/tools.json`
  gains the two tools.

### Fixed

- **MCP: `panel_selection_to_file` passes the write guard** (RC-120-09): the file it writes is
  judged before the dispatch, so an agent cannot put names of its choosing into `.ssh`, an
  autostart folder or rCommander's own places (`protected_target`).
- **MCP: list files are read through the read guard** (RC-120-09): `panel_load_list` and
  `panel_selection_from_file` judge the list file as any file an agent reads; a share
  (`\\server\share\...`) named in an agent's list is left out, never looked at (RC-080-10).
- **The rename editor and the F5/F6/F7/F8 dialogs belong to their folder** (RC-120-09): once the
  panel shows another folder (a click on `..`, the watcher, an MCP `cd`), Enter in the editor
  renames nothing and OK in a dialog says `folder_changed` instead of acting on namesakes there.
- **Windows: the recycle bin takes a link or junction itself** (RC-120-09), never what it points
  to; only its parent is resolved.
- **A resumed move keeps a source whose target was a foreign file of the same size**
  (RC-120-09): an existing target counts as already copied only with both modification times
  known and equal; a small file's part without a mark is copied again from the start.
- **Windows: names up to 255 UTF-16 units** (RC-120-09): the name check counts length as the
  platform's file system does, so a long non-ASCII name copies and unpacks.
- **FTP: at most 500,000 entries per listing** (RC-120-09), as over SFTP (`ftp_protocol`
  past it); a split line end is searched only in the new piece.
- **SSH: opening a channel, a terminal or a forwarding times out after 30 s** (RC-120-09,
  `ssh_timeout`, stage "channel setup") instead of waiting forever on a silent server.
- **SFTP: a Windows server's home `/C:/Users/me`** stays an absolute path on a Windows client
  (RC-120-09).
- **Release: `export-wiki.sh --push` publishes the handbook staged for the version**
  (RC-120-09), not a newer HEAD of the private wiki.

### Changed

- Dependencies: block-buffer 0.12.2, crypto-bigint 0.7.12, getrandom 0.4.4, hayro-cmap 0.1.2,
  hyper 1.13.1, r-efi 7.2.0, rcgen 0.14.12, serde_json 1.0.157, simd_cesu8 1.2.1.

## [0.33.0] - 2026-12-06

### Added

- **One-time code from a password manager** (RC-060-08): the secret source panel of an SSH
  connection gets a row "One-time code from" beside the seed field; picking an entry of a
  password-manager plugin (Bitwarden, say) maps the connection's `totp_seed` slot to it
  (migration 0034 lets `secret_sources` hold the kind, for plugin sources only - never the
  Windows credential manager). At the login and in a login script's "Send one-time code" the
  plugin hands out the current code (field `totp`, checked to be 4-10 letters or digits, else
  `plugin_bad_output`); the seed stays in the manager. The reference comes before a seed in the
  vault; a plugin may answer `unlicensed` (`secret_source_unlicensed`). Mapping
  stays `GuiOnly`.
- **Changing the master password** (RC-080-68): a small dialog - current password, new password,
  repeated, all masked - on the settings' Vault page ("Change master password...") and as the
  command palette's row "Change the master password", both only while a master password is set.
  A mismatch or a new password under the engine's minimum (`MIN_MASTER_PASSWORD_LEN`) is refused
  in the dialog; a wrong current password shows the engine's refusal. `vault.change_password`
  runs off the window's thread; done, the dialog says that backups made before the change still
  open only with the old password, and the status line says the password changed. A small
  question with a window of its own (`window.dialog.vault_password`); the command stays GUI
  only, no MCP tool.
- **Access keys on the settings rows** (RC-080-16): every row of the settings pages built from
  the settings schema answers to Alt with its underlined letter - a switch toggles, a field, a
  pick list or an option group gets the keyboard - with the letters planned per page and tab in
  English, German, French and Spanish; the Folders page has more rows than letters and leaves
  its last rows without. The connection manager's form fields stay without letters.

### Changed

- **Dependencies**: `serde_json` 1.0.156 and `ctutils` 0.4.9 (semver-compatible, `cargo update`;
  `cargo deny check` clean).

## [0.32.0] - 2026-12-06

### Added

- **Saved file filters in Ctrl+F12** (RC-100-92): Ctrl+F12 opens a dialog in place of the
  panel's prompt - the mask (ArrowUp/ArrowDown bring back the kept masks) and the list of saved
  filters, which a click or the arrows take into the fields and a double click shows at once;
  Save, Rename and Delete work on `filters.*`. F8's question names the entries the ignore list
  hides below what it deletes (`ignored_below`), and the ignore list's settings page has "Add
  selected" for the active panel's selection or the entry under the cursor (a whole path on
  this machine, a name elsewhere).
- **RAR archives open like folders through an installed UnRAR** (RC-120-08): with WinRAR's
  `UnRAR.exe` (under Program Files), `unrar` on the `PATH` (on Unix also `/opt/homebrew/bin` and
  `/usr/local/bin`) or the program chosen in Settings, Programs (`archive.unrar_path`, protected,
  never set over MCP), Enter opens a `.rar` - a volume set too - like a folder: subfolders, F3,
  Quick View, F5 out and Alt+F9 read it. rCommander ships no UnRAR: the program runs as its own
  process (`unrar lt` lists, `unrar p` prints one entry, a cancelled read kills it), with fixed
  arguments and the archive path after `--`, only on a file of this machine. RAR stays
  read-only (`rar_read_only`); encrypted names or entries are `rar_encrypted` ("open it in
  WinRAR"), no RAR password is asked. Without a program Enter opens the file with the system's
  program as before, and the status line names the setting once per run. The archive search
  does not enter RAR archives. New fuzz target `rar_listing`.

### Changed

- **No comparisons with Total Commander in visible texts** (RC-120-07): 24 settings help texts
  and the sort option "Like Windows" (all four languages), the MCP tool descriptions, parameter
  docs and server instructions, 4 command summaries, the keys inside dialogs and the generated
  keyboard reference (its Total Commander section and intro go; `keymap/tc.json` stays for the
  tests), the crate descriptions of `rc-rename` and `rc-checksum`, `README.md` and `ROADMAP.md`
  describe each feature on its own. The name stays where a feature reads Total Commander's files
  or formats: the import (`wincmd.ini`, `wcx_ftp.ini`), `.bar` files, `cm_` names and the split's
  `.crc` file. The repo lint `no_tc_comparison` keeps it so; `RELEASE-NOTES.md` and the release
  skill carry the rule.
- **Fuzzing on a current nightly** (RC-120-06): `RC_FUZZ_NIGHTLY` moves from nightly-2026-10-01
  to nightly-2026-12-05; the query cycle (E0391) on russh/ssh-key that stopped November's
  nightlies is gone, all 13 targets build and ran 60 s each without a finding.

### Fixed

- **Tests for the last small GUI fixes of the audit** (RC-080-53): the terminal's follow notice
  clears once the shell reached the panel's folder and leaves a later message alone, a master
  password shorter than eight characters keeps the prompt open with the engine's refusal, and
  the import tables name every connection kind by its catalogue name - each through the app.
- **"Install updates by themselves" is locked where it cannot work** (RC-100-07): for an
  installation that does not install updates itself (an unknown one or a package manager's) the
  Updates page shows the setting's reason instead of choices that would do nothing, and takes no
  change of it.
- **`multi_rename_apply` answers how the run ended** (RC-080-64): the tool waits up to five
  seconds for its job and answers with it as it ended - failed or completed, whether the
  automatic undo was on, and the `rename_stopped` report with `rolled_back` or each entry left
  under a temporary name - so an agent needs no `ops_list` for it; a longer run answers queued as
  before.

## [0.31.0] - 2026-12-06

### Changed

- **A terminal belongs to its folder tab** (RC-120-04): each tab has its own view (files,
  terminal or tree) and its own terminal sessions; a click on another tab shows that tab's files
  or its own shell instead of keeping the panel's terminal under another tab's path bar. The
  terminal bar and Ctrl+Shift+A list the shown tab's sessions; a new tab (Ctrl+T) and a tab
  copied to the other panel show their files; closing a tab (also "Close all tabs") ends its
  sessions without a question; a session that ends in a tab not shown turns only that tab to its
  files. Ctrl+U keeps each panel's terminal, Ctrl+Shift+U moves the terminals with the tab rows;
  `terminal.show` of a session in another tab shows that tab. Workspaces keep their panel-level
  view and terminal (the active tab's); a tab row a workspace or an import replaces hands its
  sessions to the panel's active tab. MCP: `terminal_list` names a session's panel through its
  tab, `shown` is whether its tab shows it.
- **lofty 0.26 in the media viewer** (RC-120-05): `plugins/media-viewer` (0.1.1) reads audio
  with lofty 0.26 (and `lofty_attr` 0.14). The API the viewer uses is unchanged; MP3 files now
  also list their Lyrics3 and Lyrics3 v2 tags, which 0.25 skipped, a FLAC's undersized comment or
  picture block is skipped with the rest of the file read, and an ADTS frame shorter than its
  header no longer loops until the plugin's fuel runs out. DSF and DFF get names should a file of
  another extension hold one.
- Dependencies before 0.31.0, all semver-compatible (`cargo update`, 4 packages): `russh` 0.66.1,
  `async-process` 2.6.0, `async-signal` 0.2.15 and `memchr` 2.8.4; the russh patch is verified
  against the live servers (RC-110-69).

## [0.30.0] - 2026-12-05

### Added

- **Rename by clicking twice slowly on a name** (RC-120-03), as Total Commander's `InplaceRename`
  and the Explorer: a plain press on the name of the entry under the cursor of the active panel
  opens Shift+F6's editor in the list once 500 ms passed without another press. A double-click
  still opens; a key, another press, a drag, a press right after a double-click or the cursor on
  another entry renames nothing. In the full view only the name column counts, in the brief view
  and the thumbnails the whole cell. Setting `mouse.click_twice_renames` (page *Folders*, on).

### Changed

- **Release checks on GitHub** (RC-120-02): with `--push` the release chain leaves `test`
  (`check.sh --full`) and the Windows and Linux x64 packages to the public CI of the release
  commit. `ci.yml` has a `package` job that builds both archives in the release profile from the
  unsigned bundled plugins, in a run of every system and not on a push to `main`;
  `verify-artifacts` waits for the run, takes its archives with `gh run download` and checks them
  as before, and a red run or a missing archive holds the tag. Such a run compiles nothing on the
  workstation, takes no build lock and does not stop for another project's build. `--push --local`
  (also in `release-start.sh`) keeps the checks and packages here; without `--push` everything is
  local as before.
- Dependencies before 0.30.0: `fontconfig-parser` 0.5.9 (drops `roxmltree` 0.20) and `sync_wrapper`
  1.0.3 (semver-compatible).

## [0.29.0] - 2026-12-05

### Changed

- **SSH library `russh` 0.66** (RC-110-97): `russh-cryptovec` and `russh-util` 0.66, `ssh-key`
  0.7.0-rc.13 (the version russh pins, RC-110-98). Its default features keep every algorithm 0.65
  had; new are the ML-DSA hybrid keys and per-direction cipher negotiation. It fixes
  GHSA-x27v-4rm5-89m6 (host and user certificates confused) and GHSA-x28r-6p66-v6mv (agent server
  `LOCK`), neither of which rCommander uses. No change in rCommander's code; chrono leaves the
  lock entirely.
- **Plugin guest bindings `wit-bindgen` 0.64** (RC-110-99), in the workspace and the four SDK
  templates: the guest side's WIT tools move from 0.262 to 0.264, one line beside the host's 0.263
  (Wasmtime 51) as before. The WIT contract is unchanged; all 25 bundled plugins build and pass
  `plugin conformance`. `windows` 0.101 waits for iced, russh and trash (RC-120-01).
- Dependencies before 0.29.0: `signal-hook-registry` 1.4.9 (semver-compatible, the only one).

## [0.28.1] - 2026-12-05

### Changed

- **`deny.toml` no longer ignores RUSTSEC-2026-0543** (chrono unmaintained): chrono left the
  tree of every target `cargo deny` checks; only `russh-util` still names it, for `wasm32`, which
  rCommander does not build. `cargo deny check` warned that the exception matched nothing.
- GitHub Actions: `EmbarkStudios/cargo-deny-action` 2.1.5 (cargo-deny 0.22.2), `taiki-e/install-action` 2.90.11, `sigstore/cosign-installer` 4.1.4 and `softprops/action-gh-release` 3.0.5 (Dependabot PR #26; every pinned SHA checked against its release tag).
- Dependencies before 0.28.1, all semver-compatible (`cargo update`, 62 packages): among them
  `rustls` 0.23.48, `rmcp` 3.12.1, `wasmtime` 51.0.1 with `cranelift` 0.138.1, `muda` 0.22.2,
  `jiff` 1.1.0, `blake3` 1.8.9, `sha2` 0.11.3, `http` 1.6.0 and `clipboard-win` 5.5.0; the
  licence records follow the new versions.

## [0.28.0] - 2026-11-30

### Fixed

- **The weekly fuzz run on GitHub** (RC-110-68): its first run (2026-11-29) broke on every target
  before fuzzing anything - the prebuilt cargo-fuzz the runner installs builds for
  `x86_64-unknown-linux-musl` unless told otherwise, and the address sanitizer does not build
  there. `scripts/fuzz.sh` now passes the host target `rustc -vV` reports to every cargo-fuzz
  call and runs nothing when rustc names none.

### Changed

- **The inactive panel's cursor outline is a setting, off by default** (RC-110-96): the 1-px
  outline RC-110-77 drew around the inactive panel's cursor row made the inactive side look more
  active than the active one. It is off again and comes back with
  `appearance.inactive_cursor_outline` (Settings, Lists) for low vision; its colour is the new
  theme token `cursor_outline_inactive` (theme editor, Accent group), which defaults to the
  theme's `list_text_secondary` - also for a theme saved before the token existed.

- **Archive libraries `sevenz-rust2` 0.27 and `lzma-rust2` 0.26** (RC-110-95): 7z reading
  recovers an archive with a zeroed start header without running long on a crafted one, and a
  crafted files list can no longer make the header parse run long; LZMA2 rejects a chunk that
  may not follow the one before it at once. No change in rCommander's code; `lzma-rust2` stays a
  single version in the tree.
- Dependencies: `curve25519-dalek` 5.1.0 (RUSTSEC-2026-0620, the AVX-512 backend's scalar
  multiplication; rCommander never builds that backend), `suppaftp` 13.1.0, `zip` 9.9.0,
  `ahash` 0.8.15, `arrayvec` 0.7.9, `ipnet` 2.12.3 and `zune-core` 0.5.4.

## [0.27.0] - 2026-11-27

### Added

- **"Remove old versions..." on the Plugins page** (RC-110-55): one button removes every old
  plugin version at once - each one that does not run (older or newer, the one Roll back
  returns to included) and each one that does not verify, such as builds under a key this
  build no longer trusts. It is pressed only when there are any, asks first with the list
  (plugin, version, reason) and ends with the count in the status line. The running, staged and
  pending versions, a version an open viewer holds (named and left) and a bundled version the
  shipped packages still hold stay. Engine command `plugins.remove_old`
  (`GuiOnly`: without versions the list, with the confirmed ones their removal, only of those
  still old); `rc_plugin_host::installed::bundled_versions`; MCP
  `omitted(GUI only: human decision)`.

### Changed

- Dependencies: `blake3` 1.8.8, `cc` 1.12.0, `find-msvc-tools` 0.1.16 and `rmcp` 3.12.0;
  `constant_time_eq` 0.4 left the tree.
- **Mutation tests on the security areas** (RC-110-70): `cargo-mutants` ran once over
  `rc-vault`, `rc-update`'s signature check and the MCP write guard; each of the eight surviving
  mutants is now caught by a test - the verifier's content and the KDF floor's values, a vault
  created by another process, the redacted master password, the replay check's edges (the
  expiry instant and the full clock skew are still accepted), the listed trust keys, and a
  folder on a server that is never judged by the local folder of the same path. Results in
  `docs/development.md`.

### Fixed

- **`run-windows.ps1` passes every argument through** (RC-110-52): no advanced parameter
  binding any more, so `--out` is no longer taken for `-OutVariable`/`-OutBuffer`, and the
  arguments reach `rcommander.exe` quoted for the Windows command line (values with spaces
  included). The command `run-windows.sh` prints for a read-only C: quotes every word for
  PowerShell and is pasted as it is; it exits 3 then. `screenshots.sh` on a read-only C: stages
  its run in `artifacts/screenshots/<version>-raw/` (read and written through `\\wsl.localhost`)
  and waits for whoever runs the printed command.

## [0.26.1] - 2026-11-26

### Changed

- Dependencies: `allocator-api2` 0.2.22 and `zerocopy` 0.8.66 (semver-compatible, before 0.26.1).
- GitHub Actions: `EmbarkStudios/cargo-deny-action` 2.1.3 (cargo-deny 0.22) and `taiki-e/install-action` 2.90.8 in every workflow (Dependabot PR #25, `fuzz.yml` included).
- **muda 0.22** (RC-110-94): the native menu bar's crate from 0.21.2 to 0.22.0. Its one break,
  `MenuEvent::set_event_handler` taking an `Arc` handler and replacing the one before (0.21 kept
  only the first), is followed in `platform/menu_bar.rs`; Windows' dark bar now draws item icons,
  which rCommander's bar has none of. With it nine crates share `windows-sys` 0.61 instead of
  0.59 and `tempfile` takes `getrandom` 0.4; no new crate.

## [0.26.0] - 2026-11-26

### Added

- **A CycloneDX SBOM with every release** (RC-110-73, audit 2026-11-25 Licences #7): the
  Release workflow writes `rcommander-<version>.cdx.json` and
  `rcommander-<version>-plugins.cdx.tar.gz` (one SBOM per bundled plugin) from `Cargo.lock` with
  cargo-cyclonedx 0.5.10 (pinned in `scripts/lib/tool-versions.sh`, installed `--locked`, in a
  read-only job), attaches them to the GitHub release and lists them in `SHA256SUMS`;
  `scripts/release-assets.sh sbom`.
- **Legal notices in the app and the README** (RC-110-75, audit 2026-11-25 Legal #1, #2, #6-#8,
  Licences #10): the About tab names the copyright holder, says rCommander comes without any
  warranty and may be passed on under GPL-3.0-or-later, and its *Show licence* button opens
  rCommander's own licence text, which now leads the Licences tab's texts while the filter is
  empty or names it. The update check's help says GitHub sees the IP address and the version;
  the MCP switch's help says an agent passes what it reads to its AI client's provider. The
  README gained Privacy and Trademarks sections and the warranty disclaimer.
- **Windows' accessibility settings followed** (RC-110-79, audit 2026-11-25 Accessibility #2, #8):
  while Windows' high contrast is on, the whole window draws the built-in High contrast theme in
  the contrast theme's own colours (window, text, highlight, link and grey text), switched on and
  off while the app runs; Windows' text size (Settings, Accessibility, 100 to 225 %) scales the
  whole interface, also at run time; with a screen reader running (Narrator, NVDA, JAWS) the
  Windows menu is the menu bar unless `appearance.menu_bar_style` was ever set - it is the one
  part of the window a screen reader reads. `docs/accessibility.md` brought up to date (menu,
  the keyboard's reach from `reach.json`, the colour-only marking as a reasoned deviation, the
  limits). Linux and macOS unchanged.
- **The live suites run every week on GitHub** (RC-110-69, audit 2026-11-25 Tests #2): the
  workflow `.github/workflows/live.yml` starts the test servers as containers - OpenSSH for SFTP,
  the SSH terminal and `rcommander mcp`, vsftpd, pure-ftpd and ProFTPD for FTP and FTPS - and runs
  the `#[ignore]`d live tests against them, every Monday on the public `main` and by hand on any
  branch (`gh workflow run live.yml --ref ci/<branch> [-f suite=sftp|ftp]`). The servers' container
  definitions and each suite's `run.sh` moved from the unexported `scripts/live/` to the public
  `scripts/live-servers/`; `scripts/live-tests.sh` runs both locally as before. A job that changes
  `rc-remote`, the engine's `remote` module or a protocol dependency names a live run as
  acceptance (`AGENTS.md`, the `wave` skill).
- **Fuzzing every week, and four new fuzz targets** (RC-110-68, audit 2026-11-25 Tests #1, #7):
  `.github/workflows/fuzz.yml` runs `scripts/fuzz.sh` on GitHub every Sunday and by hand, every
  target 5 minutes on the pinned nightly; the corpus lives on in the cache `fuzz-corpus-*` and as
  an artifact, a finding fails the run and uploads its reproducer. New targets: `mcp_request`
  (rmcp's stdio framing, then the argument check before the gate), `ssh_config` (the connection
  import), `update_manifest` (the signed envelope, and fuzzed payloads behind a valid signature)
  and `rename_pattern` (masks, case, search and replace and counter, planned and scheduled);
  `fuzz.sh` writes their seeds. `rc_mcp::check_arguments` and
  `rc_engine::import::ssh_config::parse_str` are `doc(hidden)` public for the targets.
- **Property tests, clock-free watcher tests, Windows logic tested everywhere** (RC-110-70,
  audit 2026-11-25 Tests #4, #5, #8-#10): `proptest` checks the multi-rename rendering
  (`rc-rename`), the vault's value envelope and a sealed export (`rc-vault`) and the path
  normalisation (`rc-vfs`: WSL shares, the `\\?\` prefix, network shares, archive entry names)
  for any input. The file watcher's tests wait for the loop to settle instead of sleeping one to
  three seconds; the loop takes the engine's events before its own signals. The drive letters,
  the shell start's window and cancel handling and the locale format's decoding left their
  Win32 modules for portable, tested code. `docs/development.md` holds the place for the
  coverage table and the mutation tests of the vault, the update signature and the MCP write
  guard; every wave runs the Windows CI (`wave` skill).

### Fixed

- **Archive names Windows cannot hold** (RC-110-92): on Windows an archive entry named
  `a/C:/x.txt` or `b.txt:Zone.Identifier` could be joined to the target as a drive or a data
  stream - a zip slip past the cleaning of leading drives, and a way to overwrite a file's
  Mark-of-the-Web. Every part of an entry name is now made a name Windows can hold, as 7-Zip
  unpacks it there: `<>:"|?*` and control characters become `_`, a device name (`CON`, `NUL`,
  `COM1` ...) gets a `_` in front, a trailing dot or space becomes `_`. The archive view, the
  MCP `archives_list`, unpacking and F5 out of the archive all use the new names (`a\C_\x.txt`,
  `b.txt_Zone.Identifier`). Linux and macOS keep the names as stored.
- **Large folders sort and list at their old speed again** (RC-110-93): since the Explorer-like
  name order (RC-110-84) every name comparison ran up to three passes, and since the local listing
  arrives in parts (RC-110-66) a complete folder was held twice until its listing ended. Two ASCII
  names are now compared in one pass of their bytes and equal names at once, in the same order;
  the last part of a listing hands its entries to the panel instead of a copy.
- **Umlauts and accents sort at their letter** (RC-110-84, audit 2026-11-25 Text #3): names were
  compared by their lowercased code points, so `Äpfel`, `Éclair` and `Ölbild` landed after `Zebra`.
  Windows' word sort now reads a letter first by its base (its canonical decomposition, NFD,
  without the accents, `ß` as `ss`), as Explorer and Total Commander do; accents decide only
  between names otherwise equal, the one without first, and a decomposed name sorts as the
  composed one. Numbers stay by value; the Linux order is unchanged. No allocation per
  comparison (`rc-engine/src/sort/fold.rs`); `unicode-normalization`, already in the tree, is a
  workspace dependency now.
- **Hidden characters in names, server clipboard, archive bombs** (RC-110-62): the file list,
  the status lines and the dialogs show control, zero-width, direction and other format
  characters (Unicode Cf) spelled out, as the MCP questions do, so `photo<U+202E>gpj.exe` no
  longer shows as the picture `photoexe.jpg`; a joiner inside an emoji or a Persian word stays.
  `terminal.osc52_remote` is off by default, so a program on an SSH server no longer fills the
  clipboard until the person allows it (a value stored earlier stays). The archive bomb limit is
  64 GiB unpacked instead of 1 TiB, and an unpacking that would not fit the target drive's free
  space fails at once with `not_enough_space` (bytes needed and free) before writing anything.

- **Visible labels instead of placeholders** (RC-110-78, audit 2026-11-25 Accessibility #6): text
  fields named only by a pale placeholder (2.95:1) that vanished with the first letter now carry
  a caption beside or over them - the master-password prompt, the port-forward editor, the
  workspace name and, found on the way, the database export and import passwords, the login-script
  editor, the comment (Ctrl+Z), the SSH command, the import pages (ssh config, Total Commander,
  Remote Desktop Manager, key passphrases), the inline names of connections and themes, the
  filters and searches over the lists, the plugin package, the multi-rename preset name and the
  colour rules. Every placeholder left is an example or a hint, drawn at 4.5:1
  (`theme::text_field`); the captions come from `theme::layout::captioned` and
  `captioned_beside`. The repo lint `field_labels` finds a field without a label it can see.
- **Bundled viewers translated** (RC-110-85, audit 2026-11-25 Text #4): 13 of the 25 bundled
  plugins - CSV, JSON, XML, YAML, log, diff, web code, SVG, shell, PowerShell, batch, config and
  Dockerfile viewers - shipped only `en.json`, so their names, descriptions, setting labels and
  error texts stayed English in German, French and Spanish. Each ships `de.json`, `fr.json` and
  `es.json` now, at a new patch version with its `CHANGES.md` entry; the repository lint
  `plugin_catalogues` requires all four catalogues with English's keys and placeholders of every
  bundled plugin.
- **MCP protection lists completed** (RC-110-58): an agent's Total Commander import skips every
  hotlist entry and tab on another machine's share (`network_path`) and never asks whether it
  exists, so the preview no longer makes Windows sign in to that server; the read guard refuses
  browsers' signed-in sessions (`cookies.sqlite` with its `-wal`, Chromium's `Cookies` and
  `Local State`, Firefox's `webappsstore.sqlite`); the write guard protects macOS's
  `Library/LaunchAgents` and `Library/LaunchDaemons` and Windows' `%LOCALAPPDATA%\Programs`;
  `ftp.ask_plaintext` is a protected setting that only the window switches.
- **Mark-of-the-Web kept** (RC-110-56, audit 2026-11-25 Security #1): copies, moves and unpacking
  dropped the `Zone.Identifier` stream, so a downloaded `.exe`, `.lnk` or `.docm` taken out of a
  zip, or copied from a server, ran without SmartScreen or Office's protected view (the class of
  7-Zip CVE-2025-0411). A file written onto a local disk now gets its source's stream, its
  archive's zone (at least the internet's, URLs kept) or, from SFTP/FTP, the internet's zone
  with the server as `HostUrl`; Enter on a file in an archive marks the temporary copy the same
  way. `rc_ops::zone` holds the rule (portable, tested) and the stream access (Windows only);
  the remote edit's `mark_from_internet` moved there. A zone that cannot be written (FAT) is
  listed once as `zone_not_kept` and never fails the copy.
- **All folder sizes in batches** (RC-110-63): Alt+Shift+Enter put every counted folder into the
  panel on its own - one copy of the counted sizes under the engine's lock and one event per
  folder, each event counting the whole folder again for the status line; over thousands of
  small folders the window's event buffer overflowed and the panels were read anew. The results
  now go in at most every 100 ms with one copy and one event (a long count does not hold back
  the ones before it), and the status line adds only the sizes that changed. `scripts/perf.sh
  --cases` measures it over `RC_PERF_DIR_FOLDERS` (10 000) folders.
- **The window no longer waits for dead shares and WSL** (RC-110-64): a start folder on a share
  that does not answer is given up after 2 s - the panel opens at home and the status line says
  so - instead of the system's network timeout; the stored tabs' folders are looked for all at
  once, beside the start folders, under the same 2 s limit, no longer up to 2 s each; the
  terminal picker's WSL list is read
  after the window opens. The bundled plugins unchanged since the last start (size, modification
  time, same trust, still installed) are no longer read and verified again
  (`plugins/bundled-seen.json`).
- **Contrast of status colours, fields, the inactive cursor and the tabs** (RC-110-77): error,
  warning and success colours are now per look (`Tokens::status`, `theme/status.rs`): WinUI's dark
  ones (`#FF99A4`, `#FCE100`, `#6CCB5F`) in the dark look, where the light ones read at 2.6:1, and
  in every look fitted to 4.5:1 on its window, surface, header and lists - built-in and own themes
  alike. Text fields, text editors, pick lists and checkboxes carry a border at 3:1 (`#8A8A8A`
  light, `#9A9A9A` dark, fitted the same way; iced's own was 1.6:1); the inactive panel's cursor
  row has a 1-px outline in the lists' quieter text (its fill alone was 1.1:1); a folder tab's
  label has 5 px above and below, 24 px high at least.
- **Plural forms** (RC-110-82): a text with a count read "1 jobs selected", "1 files failed",
  "1 Aufträge geladen", "1 tâches chargées". `t!("key", count = n)` now reads `key.one` or
  `key.other` by the language's plural rule (French: 0 and 1 singular); 76 counted texts are
  pairs in all four catalogues, and the `catalogues` and `i18n_keys` lints check the pairs.
- **Numbers, sizes and dates by language** (RC-110-83): counts are grouped and sizes take the
  decimal mark of the interface's language (`1,234` and `1.5 KiB` in English, `1.234` and
  `1,5 KiB` in German and Spanish, `1 234` with a narrow space and `1,5 Kio` in French) instead
  of a narrow space and a point everywhere; the disk usage's "stopped at 1,000,000 folders" takes
  its number from the limit. The Updates page shows the offer's size and the download's progress
  as sizes (`23 MiB`, no longer whole "MB" that read 0 under 1 MiB, and "KB" ungrouped), the
  release day and the last check in the locale's date order and local time; the certificate
  dialog's validity dates likewise, no longer fixed ISO in UTC.
- **Texts with several numbers read right at 1** (RC-110-91, audit 2026-11-25 Text #1): the
  panels' status line, the properties' and quick view's file and folder counts, the disk usage
  total, the folder deletion in the connection manager, a job's progress, the inventory report,
  a checksum check, the host key import, a loaded selection, the archive test, the synchronisation
  summary and six more read "1 files", "1 dossiers endommagés" with a 1. Each number is now a part
  of its own (`i18n::counted`, `t!(in lang; ...)`), a pair chosen by that number; the frame puts
  the parts in its language's order. The repo lint `counted_texts` keeps a number a word agrees
  with out of any text but a pair; a test reads the ten texts of the audit at 0, 1 and 2 in all
  four languages.

### Changed

- Dependencies brought up to date within their compatible versions before 0.26.0: anyhow 1.0.105, clap 4.6.10, hyper 1.13.0, jiff 1.0.3, sha2 0.11.2, toml 1.2.3, zip 9.8.2, zlib-rs 0.6.9, zstd 0.14.5 with zstd 1.6.0, and 17 more.

- **The English source reworded, whole sentences, coded errors** (RC-110-86, audit 2026-11-25
  Text #6, #10, #11, #13, #15): Germanisms gone - *User commands* (was "Own commands"), *Delete
  permanently* (was "for good"), keys *stored in* the vault, the data folder *next to* the
  program, "already" before its verb; *Unselect* in the keyboard reference as in the menus; the
  window title's "made with ♥ by" translated. Status lines join whole sentences instead of
  fragments with a leading space (flat badge, search, disk usage, synchronisation, archive test).
  The MCP server's start, the multi-rename tool's names file and the drag-out folder show an
  error code's message instead of the system's English words; three new codes
  (`mcp_token_unavailable`, `mcp_port_in_use`, `mcp_start_failed`). British spelling with -ize
  written down in `docs/development.md`.
- **One glossary, French typography** (RC-110-87, audit 2026-11-25 Text #5, #7, #8, #12):
  `docs/glossary.md` names each thing per language. German follows Total Commander: *Verzeichnis*
  for a directory (*Ordner* only for the connection manager's and the hotlist's groups), *Fenster*
  for a panel, *Design* and *Arbeitsbereich* for the loanwords Theme and Workspace, quotes „…“.
  French puts U+00A0 before `:` and inside « … », U+202F before `?`, `!` and `;` - in the app's
  and the bundled plugins' catalogues, checked by the repo lint `typography`. Spanish says
  *comando* throughout and reads its vault sentences anew.

- **MCP question answered with the keyboard** (RC-110-80, audit 2026-11-25 Accessibility #7):
  Allow and Allow for this session were click-only, so a keyboard user could only deny. A second
  after a question comes on top they join the focus ring - Tab from Deny reaches Allow, Enter or
  Space presses it. In that first second no key but Escape answers: the Allow buttons are no stops
  and Enter or Space on Deny, which still has the ring, does nothing, so a key typed as the
  question appears neither allows nor denies; the next question waits its own second.
- **Thumbnails of large photos, the caches and a held cursor key** (RC-110-67, audit 2026-11-25
  Performance #6, #7, #10): a JPEG's tile comes from the thumbnail the camera embedded when it is
  large enough and has the photo's proportions, else from the photo decoded at 1/2, 1/4 or 1/8
  of its size (`jpeg-decoder`, new dependency: the image crate's decoder cannot scale) - a 24 MP
  photo takes about 1 MiB instead of 69 MiB for a 96-pixel tile; other formats as before. The
  icon and tile caches let their oldest key go in O(log n) instead of searching every key on the
  window's thread. Cursor steps that piled up behind a slow job reach the engine as one step,
  so a held arrow key no longer runs on after a slow listing.
- **Copies from disk to disk through the operating system** (RC-110-65, audit 2026-11-25
  Performance #3): a file of 1 MiB or more copied or moved between two places on this machine's
  disks goes through `CopyFileExW` on Windows - within one SMB share the server copies it itself,
  the client's network stays nearly idle - and `copy_file_range` on Linux (a reflink on Btrfs and
  XFS), instead of 256 KiB buffers through the client. Progress, pause, cancel, the overwrite
  rules, times, attributes and the Mark-of-the-Web stay as they were; a job that verifies, a
  continued part and macOS keep the stream, and a system copy that fails falls back to it. New
  `Vfs::copy_file` with `CopyWatch` (`rc-vfs`); `TimeoutFs` stops a system copy whose bytes stop
  moving for its request limit.
- **Acceptance list per release delta** (RC-110-89): `scripts/testlist.sh --since <tag>`
  (`latest`: the newest release tag) lists only the jobs with a commit or a status change since
  the tag, the release's and the wave's default; `--before <tag>` lists the rest. `--smoke` writes
  the bulk smoke list for that backlog: the open acceptance boxes by area, a few steps and one
  `Smoke passed` box per area, whose tick `--apply` carries to every box of the area.
- **Local folders listed in parts** (RC-110-66, audit 2026-11-25 Performance #4, #9): only SFTP
  and FTP sent a listing as it arrived; a local folder - also on an SMB share or `\\wsl$` - came
  as one block, and the panel showed nothing until its last entry was read. The local backend
  now reads on a blocking thread and sends parts of 4096 entries, or fewer once 100 ms passed,
  so a large folder shows its first rows while the rest arrives; a panel that moves on stops the
  reading before the next entry (`rc-vfs` `local/batches.rs`). A symbolic link onto a drive
  letter mapped to a share (`DRIVE_REMOTE`) is no longer followed to describe it, as a link onto
  a share was not: a disconnected network drive held the listing once per such link
  (`local/link_target.rs`). `scripts/perf.sh` measures the first rows beside the whole listing.
- **MCP asks before data goes to a server** (RC-110-59): where writing is allowed, saving a
  connection to a host and port no saved connection has (`connections_save`) and a copy, move,
  pack, unpack or synchronisation into a folder on a server or portable device now ask the person
  first (headless: a confirmation code); the question names the server and the number of
  entries, and "allow for this session" holds for that server only. A copy between local folders
  or from a server to this machine runs as before.
- **MCP tool list** (RC-110-60): `tools/list` leaves out the tools whose class the MCP policy
  denies (a call stays `policy_denied`); every tool carries `readOnlyHint`, `destructiveHint` and,
  for executing tools, `openWorldHint` from its class; `filters_save` and `filters_rename` are
  write, `filters_delete` destructive with a confirmation code; no description is longer than
  1500 characters (the details of `ops_copy`, `connections_list` and `import_total_commander`
  are in the server's instructions). The tool contract - every tool's name, class and input
  schema - is the snapshot `crates/rc-mcp/tests/tools.json`, held by `tests/tool_contract.rs`; a
  change on purpose rewrites it with
  `RC_MCP_WRITE_TOOLS=1 scripts/cargo.sh nextest run -p rc-mcp --test tool_contract` and is named
  here.
- **Roadmap and job files cleaned up** (RC-110-88): `ROADMAP.md` and `docs/roadmap.md` state
  where rCommander stands since the public releases, with every milestone in the status table
  and a word on milestone versus version; the Windows beta job (RC-080-06) is closed as overtaken
  by the release chain.
- **Third-party licence texts in every package** (RC-110-72): `scripts/licenses.sh` also writes
  `THIRD-PARTY-LICENSES`, the licence texts of all 672 shipped crates - the program's on every
  platform and, new, the 40 more the bundled plugins compile in on wasm32 - each text once,
  headed by the crates it covers, read from the crates' own archives (56 without a licence file
  take a sibling crate's or a standard text through `overrides.json`); `--check` in the
  preflight. Every package carries it (zip, tar.gz, deb, rpm, macOS, Homebrew), the deb and rpm
  also a DEP-5 `/usr/share/doc/rcommander/copyright` made from it, and the About page's Licences
  tab shows the texts of the crates its filter matches. `NOTICE` adds the iced_term fork, iced's
  Iced-Icons font, PDFium's Foxit fonts and Adobe's CMaps of the PDF viewer, Cantarell and Lato
  with the OFL; `LICENSE-MIT` beside the MIT code (`plugins/`, `sdk/`, `rc-plugin-text`).
- **Contracts documented** (RC-110-90): the plugin contract's comments say the formats of
  `modified` (RFC 3339, UTC) and the `attributes` bits and mark `entry` and `entry-kind` as
  reserved for the file-system and packer worlds - comments only, still `rcommander:plugin@0.6.0`,
  the SDK templates' copies with it; `docs/plugins.md` records one package for every world, also
  at 1.0. A new update manifest schema gets a file name of its own while every release keeps
  publishing schema 1 at `rcommander-update-<channel>.json` (`docs/security/updates.md`, a test
  pins the names). `docs/security/mcp.md` points at symbols instead of line numbers.

### Changed

- **MCP: strict arguments** (RC-110-57): every tool refuses an argument it does not take instead
  of dropping it - `ops_move {"source": [...]}` moved the panel's selection - and every input
  schema says `additionalProperties: false`. The arguments are checked against the schema before
  the policy and the question: a key the tool does not take, a missing or mistyped argument, a
  value off its list or a `limit` above its maximum (1000; `dirs_compare` 5000) is the tool error
  `{"code": "invalid_params"}` naming the argument, never its value, and nobody is asked about a
  call that would not parse. A fault only the tool's own parse finds answers the same code
  instead of rmcp's plain text. A `limit` of 0 or above the maximum is no longer cut silently.
  The code argument `confirmation` stays accepted by every tool. A repository lint
  (`strict_params`) refuses a new parameter type without `deny_unknown_fields`.
- **MCP: lists in pages** (RC-110-61): `list_dir`, `archives_list` and `connections_list` answer
  at most `limit` items (1000 when omitted, at most 1000) with `total`, `truncated` and a
  `next_cursor` to pass back as `cursor`; the listing is kept between its pages (the file
  search's page store), so the pages of one folder repeat or skip nothing. A cursor of another
  call or folder is `invalid_params`. A panel's state names at most the first 1000 selected
  names, with `selected_count` and `selection_truncated`. Tool answers are compact JSON instead
  of indented.

## [0.25.1] - 2026-11-22

### Changed

- **Window title** (RC-110-53): "rCommander <version> - made with ♥ by Alexander Herling /
  DEGOYA.digital" instead of "- © Alexander Herling"; the author with the company, as
  `Cargo.toml` names it, in all four languages.

### Fixed

- **Rebuilt bundled plugins replace the installed ones** (RC-110-54): a bundled plugin rebuilt
  under an unchanged version - all 25 in 0.25.0 - stayed installed in its old build, while the
  start compiled the new build to verify it at every run; the compile cache's prune then removed
  that entry again, as no installed component owned it, so every start compiled every bundled
  plugin (1.8 s on Windows). An installed bundled version that verifies, is signed by the
  bundled package's key and differs from it is now replaced by the package, its switch, version
  choice and settings kept; from the next start the cache serves it.

## [0.25.0] - 2026-11-22

### Changed

- **crypto-common 0.1.7** (RC-110-46): the digest stack under Cranelift and Wasmtime's cache on
  crypto-common 0.1.7, which pins generic-array to 0.14.7 (down from 0.14.9); nothing in the
  lock needs a newer 0.14, and no crate of the workspace uses generic-array directly. With it
  hashbrown 0.17.2 and russh 0.65.4, compatible updates.
- **Rust 1.100.0** (RC-110-51): the toolchain pin and the workspace's `rust-version`; with it
  cargo-nextest 0.9.152, cargo-llvm-cov 0.9.2 and nfpm 2.49.0 (checksum-pinned). wasm-tools
  stays on 1.261.0, the version the bundled plugins and the SDK are built with.
- **russh-sftp 4.0.0** (RC-110-50): SFTP on russh-sftp 4 instead of 3.0.1. Its breaks are file
  and directory handles typed as bytes (`SftpHandle`) instead of `String`, in the client and the
  server handler; the listing and the test server's SFTP subsystem take them, paths stay
  strings. Through the library: a status code outside the protocol draft is a plain failure
  instead of a broken answer, extended attributes are read past instead of misreading the rest
  of a listing, a file type is matched exactly (a socket or block device is no longer taken for
  a directory), a request after the session ended fails at once, and the request timeout counts
  from the moment the request is sent. russh-sftp no longer brings chrono (`deny.toml`).

### Fixed

- **Plugin compile cache switched on, viewers preloaded** (RC-110-48): the start compiled every
  bundled plugin again with Cranelift (2.6-2.8 s of a 3 s start with 25 plugins), because
  nothing configured `rc-plugin-host`'s compile cache. `Engine::attach_plugins` now configures it
  under `<data dir>/plugin-cache` (the portable folder in portable mode) before anything can
  compile a plugin, a failure a warning; `start_plugins` prunes it after the sweep by the
  installed components (`installed::component_digests`), in the background. Once the window is
  open the viewer plugins are loaded into the window's set in the background, so the first F3
  or Quick View no longer waits for them; new setting `plugins.preload_viewers` (on, protected).

## [0.24.3] - 2026-11-21

### Changed

- **`deny.toml` without the rsa exception**: RUSTSEC-2023-0071 (the Marvin timing attack) is fixed
  in rsa 0.10.0, which the lock holds; `cargo deny` reported the exception as no longer matching.
- **notify 9.0.0** (RC-110-42): the panels' folder watcher on notify 9 instead of 8.2.2, same
  features (FSEvents on macOS, no kqueue). No code change: none of notify 9's breaking changes
  touches the calls `rc-engine` makes. A deleted watched folder is now reported on Windows too,
  and lost notices there come as a rescan; both read the panel again as on Linux. New
  dependency `xxhash-rust` (BSL-1.0).
- **suppaftp 13.0.0** (RC-110-43): FTP/FTPS on suppaftp 13 instead of 12.2. Its one break
  (`mdtm` and its listing parser on jiff instead of chrono) touches nothing rCommander calls, so
  no code changed; suppaftp no longer brings chrono, and `deny.toml`'s chrono exception names
  the four crates left.
- **Wasmtime 51** (RC-110-44): the plugin host on wasmtime 51.0.0 (Cranelift 0.138) instead of
  50.0.3, and its test components' `wat` 1.263, `wit-component` and `wit-parser` 0.263 with it,
  the wasm-tools line Wasmtime 51 brings, so the lock keeps one host-side wasm-encoder. No call
  of the host changed; the limits (memory, tables, fuel, epoch deadline), the compile cache and
  the plugin contract are as before. `wit-bindgen` stays on 0.63, the newest; wasmtime's cache
  moves from directories-next to directories and zstd 0.13 to 0.14.
- **File times through `std::fs`** (RC-110-45): `rc-vfs` and the test servers of `rc-remote` set
  modification times with `std::fs::set_times` and `set_times_nofollow` (stable since Rust 1.99)
  instead of the `filetime` crate, which no workspace crate depends on any more (tar still
  brings it into the lock). A symlink's own time is still set without following it, a folder's
  time on Windows still opens with backup semantics, the access time stays untouched.
- **Compatible updates before 0.24.3**: russh 0.65.3; filetime 0.2.30, which only tar still
  brings now (generic-array 1.4.5 leaves the lock).

## [0.24.2] - 2026-11-21

### Changed

- **Compatible updates before 0.24.2**: cc 1.11.3, clap 4.6.9, form_urlencoded 1.2.3, jiff
  1.0.2, postcard 1.2.0, toml 1.2.2 (toml_edit 0.25.20, toml_parser 1.1.6), url 2.5.9, walkdir
  2.5.1, zcheapstr 1.4.0, zerocopy 0.8.64, zip 9.8.1. filetime stays on 0.2.29: 0.2.30
  deprecates the calls `rc-vfs` makes in favour of `std::fs::set_times`, a change of its own
  (RC-110-45).

## [0.24.1] - 2026-11-21

### Changed

- **jiff 1.0.1** (RC-110-41): dates and times on jiff 1.0 instead of 0.2.46. `Zoned` is
  `ZonedDateTime` now, and turning a point in time into a `SystemTime` can fail: a file time
  outside what the system can hold is shown as none, where it panicked before. Every stored and
  published text and every date pattern is unchanged, held by the tests of RC-110-36.

## [0.24.0] - 2026-11-21

### Changed

- **Engine errors in groups** (RC-110-35): the own variants of the imports, the comparison and
  synchronization, the session requests, the settings and the multi-rename are groups of
  `EngineError` (`ImportError`, `CompareError`, `SessionError`, `SettingsError`,
  `MultiRenameError` under `rc-engine`'s `error/`); `error.rs` is down from 499 to 381 lines.
  Every code and message is unchanged, held by a table written before the split.
- **Dates and times on jiff instead of chrono** (RC-110-36): chrono is unmaintained
  (RUSTSEC-2026-0543). Every crate of the workspace reads and writes times with jiff 0.2; the
  stored and published texts (update manifest, `update.state`, the install journal,
  `update.status`, the multi-rename's moments and undo log) and every date pattern stay as they
  were, each pinned by a test. chrono stays in the tree through rmcp, russh-sftp, russh-util,
  schemars and suppaftp, and so does its exception in `deny.toml`.

### Fixed

- **FTP and FTPS connect right after the answer** (RC-110-37): a connection the question before a
  password in clear (`ftp.ask_plaintext`) or about an untrusted, changed or expired certificate
  stopped no longer puts `ftp_plaintext_unconfirmed` or `certificate_*` into the panel's status
  line while the dialog asks. The window keeps the attempt - a drive change, a path, a hotlist
  entry, "Open in panel" or a copy onto the server - and "Send this time", "Send until rCommander
  ends", "Accept once" and "Trust and save" run it again in the same panel; "Cancel" and a panel
  that moved meanwhile drop it. The answer texts no longer say "Connect again". MCP calls are
  unchanged: they fail with the code and are not repeated.

### Added

- **Network shares on macOS** (RC-110-40): "Map network drive" and "Disconnect network drive"
  work on macOS. The share (`smb://server/share` or `\\server\share`) is mounted under
  `/Volumes` through AppleScript's `mount volume`, so macOS asks for the user name and password
  in its own dialog and keeps them in the keychain - rCommander never sees them; the dialog asks
  for no letter. Disconnecting unmounts the volume (`unmount(2)`), with open files only on
  "Disconnect anyway". A mounted SMB, AFP, NFS or WebDAV volume is listed as a network drive with
  its share. `drives.map_network` takes `smb://` addresses on every platform; Linux stays
  unsupported.
- **Icons on every dialog button** (RC-110-39): the dialog buttons that showed only their label -
  Back, Edit, Upload, Download, Export, Reset, Discard, Clear, Refresh, Record key, Select none,
  Not now, Go to, Count sizes and over a hundred more - show their action's icon, 18 glyphs more
  in the icon font. Text stays where the label is the content (the collision question's answers,
  a login script's step kinds), on Keep and on Apply beside OK. The setting
  `appearance.button_icons` (Appearance, on by default) shows the labels alone.

### Fixed

- **Button bar: the symbols sit in the middle of their buttons** (RC-110-39). The bundled icon
  fonts gave every glyph a left bearing of 0 while its outline starts inside the em square, so
  the text renderer drew every symbol moved left by its own margin (1.5 to 3 pixels at 16 to 24);
  the fonts carry each glyph's bearing now, which also moves the dialog buttons' icons to their
  place. The vertical bar centres its buttons.

### Added

- **Open connections in the drive bar** (RC-110-38): every connection with a session open now -
  SFTP, FTP, FTPS, a quick connection too - is a button of its own in the drive bar, with a plug
  for its symbol, and is marked "Connected" in the drive menu. A click returns the panel to the
  folder last open on that session without a new login (a session lost meanwhile reconnects as
  any saved server does); its context menu (right click, Shift+F10 on its menu row) is the
  connection and "Disconnect", which ends the session also when no panel shows it. New engine
  command `drives.connections` with the MCP tool `drives_connections`; an FTP session's start and
  end are announced as an SSH session's are, so the bar follows at once. Setting
  `drive_bar.show_connections` (on). Long server names on drive buttons are shortened in the
  middle.

## [0.23.3] - 2026-11-19

### Changed

- **Workflows**: EmbarkStudios/cargo-deny-action 2.1.2 (the public repository's pull request 23).
- **Dependencies**: nix 0.32 (the version zip brings; russh-cryptovec still brings 0.31) and
  resvg 0.50 for the SVG viewer plugin (the public repository's pull request 24).
- **Dependencies before 0.23.3**: wasmtime 50.0.3, libbz2-rs-sys 0.2.7, pin-project 1.2.0 and
  further compatible updates; filetime stays on 0.2.29.

### Fixed

- **SVG viewer 0.1.7: its complexity budgets follow resvg 0.50**. usvg 0.50 reads a `textPath`'s
  own `path` (SVG 2), joins every text child of a `<style>` and takes an empty or upper-case
  `type` as CSS, and resvg draws a pattern's content at its tile's whole pixels; the count of
  arc curves, of markers and patterns, and of pattern canvases now does the same, each with a
  test. An empty group has no layer box any more. The upstream line references in the plugin
  point at 0.50.
- **Public export**: the clone's index is emptied before the new tree is staged, so a file of the
  same size and archive time as the one it replaces is hashed anew instead of kept from the stat
  cache; the likely cause of `scripts/tests/export-public.sh` failing once on the public `main`
  after 0.23.2 while the same tree was green on `ci/0.23.2`.

## [0.23.2] - 2026-11-19

### Changed

- **Workflows**: taiki-e/install-action 2.90.5 (the public repository's pull request 22).
- **Dependabot** no longer proposes wat, wit-component, wit-parser, pulldown-cmark and x11rb:
  each is pinned to the version Wasmtime, iced or winit brings, and an update alone would add a
  second copy (the public repository's pull requests 20 and 21, declined).
- **Dependencies before 0.23.2**: russh 0.65.2 (with the ssh-key 0.7.0-rc.12, rsa 0.10.0 and
  pkcs1 0.8.0 it pins), rmcp 3.11.0, sqlx 0.9.1, suppaftp 12.2.2, trash 5.4.0, wasmtime 50.0.2,
  zip 9.7.3 and further compatible updates; zip brings nix 0.32 beside the 0.31 of rCommander and
  russh-cryptovec. filetime stays on 0.2.29: 0.2.30 deprecates the calls `rc-vfs` and the test
  servers use in favour of `std::fs::set_times`, which is a change of its own.
- **chrono** is unmaintained (RUSTSEC-2026-0543): accepted in `deny.toml` until rCommander's own
  use moves to jiff or time (RC-110-36).

### Fixed

- **Database: SQLite 3.54.1** (RC-110-18, RUSTSEC-2026-0459). sqlx 0.9.1 allows libsqlite3-sys
  0.40, so the bundled SQLite no longer returns uninitialised page-cache memory for a crafted
  database and `-wal` pair; the exception in `deny.toml` is gone.

## [0.23.1] - 2026-11-13

### Changed

- **Dependencies before 0.23.1**: cc 1.11.2, errno 0.3.15, rmcp 3.10.0, rustls-webpki 0.103.17 and
  zstd 0.13.5; in the workflows taiki-e/install-action 2.90.3, sigstore/cosign-installer 4.1.3 and
  softprops/action-gh-release 3.0.4 (the public repository's pull request 19).

### Fixed

- **Comments on a server: a failed write no longer costs the folder's `descript.ion`** (RC-110-24).
  Over SFTP and FTP the file was still written in place, so a lost connection or a full disk in
  the middle left it cut off or empty. `file.set_comment` now writes the new file beside the old
  one there too (`.rc-tmp-<process>-<time>-save`, the old file's permission bits where the server
  keeps them) and puts it in place with `rc_ops::replace_by_rename` (now public, RC-110-25): in
  one step where the server's rename replaces (SFTP with `posix-rename@openssh.com`), else the old
  file is removed and the new one renamed. A failure before that leaves the old file and removes
  the temporary one; a rename refused after the old file went leaves the complete new file under
  its temporary name, and the error (`io`) names that file. A temporary file a run left is never
  read as the comments. A portable device and an archive are written in place as before, and so
  are a link and a read-only file. No setting, no new command or code; the lock per folder holds
  around all of it.
- **MCP could move rCommander's program or files of its data folder away** (RC-110-19, the
  rest): the write guard judged where a call writes to, not what a move or rename takes away.
  `ops_move`, `multi_rename_apply`, `multi_rename_undo` and `queue_load` (a saved list's moves)
  now refuse with `protected_target` a source in a protected place - the program's folder, the
  data folders, `.ssh`, the autostart folders, shells' start-up files, a tool's configuration -
  and a folder that holds one (the folder above the program; for a move also a home folder
  with `.ssh` in it),
  judged as written, with links resolved and as Windows opens the name
  (`WriteGuard::refuse_taking`, `rc-mcp` `guard_write.rs`; `Engine::saved_queue_moved`).
  Deleting is unchanged - every deleting tool asks a person, and the question names the entries
  and the panel's folder -, and so are copying and reading. A rename is judged by names alone
  (the entry, and a folder above the program's or a data folder): what lies below a renamed
  folder stays in it, so a folder with a Git repository is renamed as before. No setting: the
  guard holds whatever the policy.

## [0.23.0] - 2026-11-13

### Added

- **Hint while a portable device takes a transfer** (RC-110-16): on Windows a device answers one
  call at a time, so its folder cannot be read while a copy or move onto it runs. A panel on the
  device now says so in its status line - the file at work and the job's percent
  (`file_ops/device_hint.rs`) -, `panel.refresh` (Ctrl+R) there is refused as `device_busy`
  instead of waiting behind the transfer, and a copy or move onto a file that a job which has not
  ended writes already is refused as `target_in_transfer` before it is submitted, instead of a
  second job that asks about a file that "already exists" (`rc_engine::device_transfer`). Both
  panels are read again when the job is over; a job that ends meanwhile leaves the busy device's
  panel unread. Setting `panels.device_transfer_hint` (on; off: as before). No new command; MCP's
  `panel_refresh`, `ops_copy` and `ops_copy_to` answer the two codes.

### Changed

- **Redundancies from the audit merged, no behaviour changed** (RC-110-30): the eleven
  `recover.rs` are one leaf crate `rc-recover`, re-exported by each crate's `recover.rs`;
  `BackendId::is_server`/`connection_id`, `VfsPath::file_name`, `rc_vfs::read_within` (the
  bounded whole-file reader over a `Vfs`) and one `blocking()` for the local and the archive
  backend; the name split at the last dot is `rc_rename::split_name` and
  `rc_rename::split_extension`, which part only for a name that ends in a dot
  (`rc_vfs::split_name` is gone); `Runner::follow_blocking` for pack and the archive update;
  `platform/windows/gdi.rs` with one `Com`, `Bitmap`, `MemoryDc`; one `Known<T>` behind the
  window's three `known.rs`; one lower-case hex (`hex::encode`); `rc-engine`'s own re-exports
  in `api.rs`. Deliberately kept apart, with the reason at the code: the two signature trust
  stores (`rc-plugin-host`, `rc-update`) and the three loopback rules.
- **Build workflow: cargo under the lock, one run for the generators, a shorter AGENTS.md**
  (RC-110-34): `scripts/cargo.sh` runs a cargo command under the build lock and the memory
  threshold of `scripts/lib/lock.sh` with the jobs of `RC_JOBS` and returns cargo's exit code;
  the agents' Bash guard refuses a bare `cargo build|check|clippy|test|nextest|run|doc|bench`
  and names it. `scripts/regen.sh` runs every generator (`--check`: every `--check` form) from
  `scripts/lib/generators.sh`, the list `check.sh --preflight` now takes those stages from.
  `check.sh` and `release-start.sh` put `~/.local/bin` on `PATH` in one place
  (`rc_user_tools_path`), so the pinned shellcheck is found from any shell. `AGENTS.md` names the
  scripts every session needs and points to `scripts/README.md` and `docs/architecture.md` for
  the rest (25 690 to 18 943 bytes).
- **MCP: the `Host` and `Origin` checks are tested through the router** (RC-110-23): a foreign
  host name or a web page's origin against `/mcp` and `/health` of the real server answers 403
  with `host_rejected` or `origin_rejected` (`tests/transports.rs`), so the wiring in `http.rs`
  cannot break unnoticed. `db_backup` describes its confirmation code with `confirm::argument`
  like every other tool. Where the MCP token is kept is still open.
- **Build workflow, the rest of the audit** (RC-110-33): `check.sh --full` builds the fuzz targets
  (`fuzz.sh --build`, stage `fuzz-build`); the preflight runs the script tests in parallel and
  counts lines in one call; a stale generated wiki page fails only on `main`, `development` and an
  integration branch and is a notice on a job's branch (`rc_wiki_generator`); the public CI's
  green is recorded for the exported tree, so a commit of documents keeps it; the export fetches
  three times and takes its exclude and name lists from the exported commit; `release-start.sh
  --push` asks the remotes first (`git ls-remote`). The tools' pins have one source
  (`scripts/lib/tool-versions.sh`, komac and nfpm included, `tests/tool-versions.sh` against the
  workflows), Dependabot reads the composite actions, `ci.yml` runs once per pull request,
  `deny.toml` covers `x86_64-apple-darwin`. The doubled script parts are once in `scripts/lib`
  (`RC_VERSION_CORE`, `rc_doc_section`, `rc_package_version_txt`, the package scripts' common
  part), `release-publish.sh release-text` writes the GitHub release's text, `scripts/release.sh`
  is removed. Doctests stay off, held by `tests/doc-fences.sh`.
- **Release chain without the local Linux arm64 package** (RC-110-31, owner 2026-11-13): the
  step `package-linux-arm64` is gone, `verify-artifacts` checks the Windows zip and the Linux x64
  tarball, and the preflight no longer asks for `aarch64-linux-gnu-gcc`; GitHub builds and tests
  arm64 natively (`ci.yml`, `release.yml`). A run begun with the step resumes.
  `scripts/package-linux.sh --arch arm64` stays for a build by hand.
- **The Bash guard refuses `flock <lock> cargo <compiling verb>`** (owner 2026-11-13, after
  RC-110-34): the same verbs and exceptions as bare cargo, also behind flock's options, inside
  `bash -c` and flock's own `-c`; the refusal names `scripts/cargo.sh`, the one way to compile.
  `flock` around anything that does not lock itself stays allowed.

### Fixed

- **Overwriting on a server or a device could lose the old file and the new one** (RC-110-25):
  on a server whose rename does not replace (SFTP version 3) an overwrite removes the old target
  and renames the complete `<name>.rcpart`; when that rename failed for another reason than the
  connection, the part was removed too and the server had neither. One `replace_by_rename`
  (`rc-ops` `staging.rs`) now serves the staged copy and the move within a backend, and the
  complete part stays once the old target is gone. Where the server offers
  `posix-rename@openssh.com` (OpenSSH) the part replaces the target in one step
  (`Vfs::rename_replacing`, `rc-remote` `sftp/change.rs`). A failed or cancelled overwrite on a
  portable device no longer removes the old file, which the device keeps until the new one is
  whole (`copy.rs`). An "Overwrite in place" of a server file being edited sets no mode after the
  write - the server refuses it for a file of another owner, and the upload counted as failed
  with its bytes written, the next save as a change on the server -, a mode refused after a
  replacing upload is a warning in the log, and a write in place whose edit is closed runs to its
  end while bytes move, but is let go once it took none for 30 s instead of being waited for
  (`remote_edit/upload.rs`). Defect fixes: no setting, no
  new command.
- **A cancelled copy onto a device still uploaded what it had** (RC-110-16): after a cancel or a
  failure the queue shut the target's stream down, and a device stream that keeps the file on
  this machine first (a copy within one device, a write without a size) then sent what it had to
  the device, whole, before it was removed. A device's stream is now only let go, which stops it
  (`rc-ops` `stream_pair.rs`).
- **Small defects of the core from the audit** (RC-110-26): a port forward whose `accept` keeps
  failing pauses 50 to 500 ms between tries and logs the run of failures once, instead of
  spinning a core and filling the log table (`forwards/listener.rs`). Inside a WSL distribution
  names compare as Linux compares them (`rc_vfs::case_sensitive_at`): a copy of `Makefile` to
  `makefile` or into a folder that differs only in case is no longer refused as `same_location`
  or `target_inside_source`, and "Combine files" takes the parts of the stem asked for, not
  `X.001` for `x.001`. An archive update in a folder that may not be written to reports that at
  once outside Windows, not `archive_in_use` after five tries. A moved file goes without its
  flush on Windows only when it is read-only; any other access failure now fails the move and
  keeps the source (`rc-vfs` `local.rs`). A cancel ends a stalled read while packing, updating an
  archive, splitting and combining, instead of waiting for the backend's time limit. A link moved
  from an FTP server that states the link's own size no longer fails as `verify_failed`
  (`rc-ops` `verify.rs`). A file opened out of an archive is unpacked only under a plain file
  name: `notes.txt:x` is refused as `invalid_name` instead of landing in an NTFS stream.
- **Comments: one changed comment no longer rewrites the folder's `descript.ion`** (RC-110-24).
  The file is kept line by line as the bytes it has (`rc_engine::comments`): `file.set_comment`
  writes the comment's own line anew, in the file's encoding and with CRLF, and every other line
  goes back byte for byte - before, a file that was neither UTF-8 nor UTF-16 (OEM 850, cp1250)
  was read as Windows-1252 and written back whole as UTF-8, which destroyed every other
  comment's characters beyond ASCII. UTF-8 keeps its byte-order mark or the lack of one, UTF-16
  stays UTF-16; a comment the file's encoding cannot hold is refused as `comment_not_encodable`
  and nothing is written (only a file of plain ASCII takes UTF-8 with a mark, which changes none
  of its bytes). On this computer the new file is written beside the old one and renamed over it
  with its permission bits and hidden and system attributes, so a full disk leaves the old
  comments (a link and a read-only file are written in place as before; so is a server's file,
  until RC-110-25); reading, changing and writing run under one lock per folder, so two comments
  set at once are both kept. No setting: there is no choice to make. MCP: `files_set_comment`
  unchanged, its description names the new code.
- **Jobs after missed engine events, and a quit that cannot hang** (RC-110-27): after
  `EngineLagged` the window read panels, questions and trust again, but no job - a `Finished` lost
  in the gap left the progress window and the multi-rename dialog busy for good, a lost conflict
  never asked. `reload()` now reads the queue too (`file_ops/resync.rs`): bar and queue window,
  every followed job (ended ones end as their `Finished` would have, the others take the queue's
  state and question), the multi-rename run, an archive's password, the server copies' list; the
  `Finished` that still arrives behind the gap is dropped once. The steps before the exit run in
  `exit::within(QUIT_LIMIT, ..)` (5 s, no setting: a guard like the exit's other limits) - server
  copies, tabs and places, the update, then the PAM check-ins, which went first and could cost
  the tabs; the drag folder's removal takes what the limit leaves. A second quit after the limit
  ends iced with the guard armed instead of being swallowed. No new command.
- **The window stays quick with large folders and slow handlers** (RC-110-29): the disk-usage
  window numbers its walks over the session and stops one that starts after its window closed or
  read again (`UsageMsg::Started` without its window calls `DiskUsageHandle::cancel`); a tick
  reads only the tab shown and builds its list only when the folder's sum moved. A panel's
  counted folder sizes (`PanelState::dir_sizes`) are an `Arc<BTreeMap>`, shared with every copy
  of the state and told apart by `Arc::ptr_eq`, so a cursor step after "all folder sizes" copies
  and compares no map. The button bar reads the own commands in place
  (`user_commands::known::with_commands`) instead of a copy per button and draw. Explorer's
  thumbnail handler has ten seconds for a tile and at most four may hang, so two hanging
  handlers no longer end all thumbnail loading until the restart; the thumbnails' disk cache is
  trimmed at every 128th tile written, not only at the start. A search whose events end without
  `Finished` closes as stopped instead of leaving the dialog running. The Explorer's context
  menu is made for at most 500 entries (`shell_menu::MAX_NAMES`); for more, rCommander's own
  menu opens. Defect fixes, no setting; no new command.
- **Quick View waits for the cursor to rest; the terminal gives a program the whole mouse**
  (RC-110-28): Quick View asked for a listing or an open at every step of the cursor, so an
  arrow key held through 200 entries of an SFTP folder started 200 requests and dropped only
  their answers. A step in a folder that is not local (SFTP, FTP, device, archive) now starts
  a pause by turn and only the last move's pause asks; the pause is the new setting
  `viewer.quick_view_pause_ms` (0 to 2000, default 300, 0 = no pause). A local folder is shown
  at once as before. The request is an abortable task that ends when the cursor leaves an entry
  not yet answered, when the next request replaces it and when Quick View is switched off
  (`app/viewer/quick_follow.rs`). In a terminal whose
  program set a mouse mode the wheel is reported as button 64/65, one report a notch, and the
  middle and right button through `input::mouse_report`, in SGR, UTF-8 or X10 as the mode asks -
  tmux with `mouse on` scrolls its pane, htop and mc their lists; Shift keeps wheel and buttons
  for the widget (`terminal.shift_selects`). A right click that copied nothing pastes on Windows
  only while the new setting `terminal.paste_right_click` is on (the default, as before). No new
  command.
- **The update manifest of a release, and macOS jobs without a runner** (RC-110-32):
  `scripts/release-publish.sh` hands `rc-pack` the release's `--schema-change` from
  `scripts/update-schema-change.sh` (it handed none, so every update counted as a schema change
  and copied the database first; `release.yml`'s `publish` job now checks out every tag for the
  comparison), and a missing `RCOMMANDER_UPDATE_SIGNING_KEY` is an error in `degoya/rCommander` -
  checked by the new `release-publish.sh require-key` before anything is built - and stays a
  warning in a fork or a local run. `ci.yml` leaves `macos-package` out on a push to `main`, where
  it queued for the same macOS runners as the Release run's two package jobs, and
  `scripts/public-ci.sh` starts a run whose only red jobs were cancelled without a step again
  once it has ended (`RC_PUBLIC_CI_RERUNS`, default 1, 0 off). `docs/development.md` describes
  the workflow's manifest; `scripts/sign-update.sh` is the emergency path and says that its
  hashes are the local packages'.
- **A rename to another case could replace a different file** (RC-110-22): a backend says for
  all of its paths whether case counts, so on Windows `makefile` to `Makefile` was a change of
  case only - also in a folder that tells the two apart (a WSL share, an NTFS folder flagged
  case-sensitive), where the second step replaced the other file without a question. Every step
  of the case-only rename is now a rename that never replaces (`rc-ops` `case_rename.rs`): a
  taken name is `already_exists`, the entry goes back to its old name - or stays, named, under
  its temporary one when that was taken meanwhile - and the other file or folder stays. The
  multi-rename's job already renamed that way and is now tested for it.
- **MCP could write beside the program and plant the portable marker** (RC-110-19): the write
  guard knew the data folder, `.ssh`, the autostart folders and an update's folders, but not the
  folder of the program itself. A client could put a file named `rcommander.portable` there -
  the next start would have run on an empty `data/` beside it, the MCP policy at its defaults,
  the trusted host keys and the audit log gone - or rename the program and put another file in
  its place. The guard now refuses the program's folder as a whole (as started and with links
  resolved, also for a link to the program) and the name `rcommander.portable` anywhere, with
  `protected_target` and a reason of its own (`rc-mcp` `guard_write/places.rs`). No setting: the
  guard holds whatever the policy, as for the other protected places.
- **The MCP mask let a text through that starts with an address** (RC-110-20): a string that
  parses as an address with a host was masked as an address only, and the parser drops tabs and
  line breaks and encodes spaces - so a note or `.http` file with `https://...` in its first line
  left with its `Authorization: Bearer ...`, `password=...`, tokens and private key blocks in
  clear (`files_read_text`, a terminal's screen, `ssh_exec`'s output). Only a string without white
  space or control characters is an address now; everything else is masked line by line, and
  private key blocks are replaced on both ways (`rc-mcp` `mask.rs`).
- **MCP: the network-share block reaches into workspaces** (RC-110-21): `workspaces_create` and
  `workspaces_update` took a `spec` whose tabs and terminal start folders lie below the top
  level of the call, where the block of RC-080-10 did not look - an agent could save a tab on
  `\\server\share` that Windows signs in to when the workspace is called up. The gate now reads
  the spec as the tool does and judges every tab of this machine and every start folder
  (`rc-mcp` `unc.rs`, `rc_engine` `WorkspaceSpec::local_places`): `network_path`, mapped drives
  and WSL shares as before, a workspace saved in the window untouched. The question about
  `workspaces_apply` names the workspace, each panel's tabs and its terminal instead of the id
  alone (`workspace_shown.rs`, labels `mcp_confirm.shown.*` in four languages), and the call runs
  only while the workspace reads as shown: changed meanwhile it fails with the new code
  `workspace_changed`, and a headless code issued for other tabs asks anew. No setting: the
  block of RC-080-10 has none.
- **The release chain tags the tree it tested** (RC-110-31): `scripts/release-pipeline.sh` now
  runs `docs-gate`, `archive-jobs` and `commit` before `test` and the packages; from the commit
  to the tag a step that leaves the tree other than HEAD's is red, every marker records the tree
  it began and ended on, and the gate and `tag-release.sh` want each of them on HEAD's tree
  (v0.19.0 was tagged on a tree the test had not seen). With `--push` the public CI starts right
  after the commit (`public-ci-start`) beside the checks; `stage-public` checks and commits the
  public export, wiki and website locally before the tag, `publish-public` only pushes, so
  `--resume` after the tag needs no change of the tree. A log of the earlier step order is not
  resumed. The public clones are locked for one export at a time (`rc-export.lock` in the
  clone's `.git`, `RC_PUBLIC_LOCK_WAIT`), and a push goes out only when the committed tree is
  the staged one.

## [0.22.0] - 2026-11-11

### Added

- **Button bar: context menu, free size, flat buttons, room around the symbols** (RC-110-15): a
  right click on a button or beside the buttons, or Shift+F10 and the context-menu key in a bar
  with the keyboard, opens the bar's menu - the file list's kind: Change..., Delete and Insert
  button... on a button, Edit bar..., Symbol size (16, 24, 32, 48, Other... to the settings),
  Flat buttons, Hide bar (`button_bar/context.rs`). `buttonbar.icon_size` is a number from 16 to
  48 (the text "16"/"24"/"32" of 0.21 reads as the number, also from a config export),
  `buttonbar.button_padding` (0-12, 5) and `buttonbar.flat` (off) act on both bars at once
  (`button_bar/layout.rs`); on Windows a program's or library's icon is read at the bars' size
  (`SHDefExtractIconW`). New commands `view.toggle_button_bar` and
  `view.toggle_vertical_button_bar`, run by the palette's and the View menu's rows and by Total
  Commander's `cm_VisButtonBar` and `cm_VisButtonBar2` (`tc_names`), without a default key; MCP
  `omitted` (settings_set).

### Changed

- **sevenz-rust2 0.25** (RC-110-11): 0.24.2 to 0.25.0, which takes `lzma-rust2` 0.25, so the
  second `lzma-rust2` (0.23.0) leaves the tree. The library bounds every 7z entry by its stated
  size and refuses one that ends early, as `archive_damaged` like before; an archive update no
  longer writes such an entry short into the new 7z but fails and keeps the old one. No API
  change for `rc-vfs` and `rc-ops`; its new decoder memory limit is not used, `sevenz_memory`
  still checks first.
- **quick-xml 0.42 in the Office viewer** (RC-110-12): `plugins/office-viewer` (0.1.1) reads its
  XML parts with quick-xml 0.42, which checks every event for UTF-8 - a part with a byte that is
  not UTF-8 in a name, an attribute or a comment is now damaged, as one in the text always was.
  `wayland-scanner` (build-time only) keeps 0.41, a second version in `Cargo.lock`.
- **Dependencies before 0.22.0**: the semver-compatible updates `const-oid` 0.10.3, `crc32fast`
  1.5.5, `crypto-bigint` 0.7.11, `itoa` 1.0.19, `notify-types` 2.3.0, `rustls-pki-types` 1.16.0,
  `syn` 3.0.10, `uuid` 1.29.2, `webpki-root-certs` 1.0.12 and `zip` 9.5.1 (`Cargo.lock` only;
  `cargo deny` clean, `third-party.json` regenerated).

### Fixed

- **Debug build on Windows overflowed its stack at the start**: the Windows binaries link with
  an 8 MiB main-thread stack (`/STACK:8388608` in `.cargo/config.toml`) instead of the default
  1 MiB, which the unoptimized `rcommander.exe` overflowed before its window opened.
- **Long messages in the status lines** (RC-110-17): a panel's status line and the window's
  status bar cut a message too long for the room the parts on their right leave at its end with
  `…` (`theme::fit::status_message`), so it no longer runs under the git branch, the hidden-files
  switch or the MCP status; the whole message shows in a tooltip, wrapped, only when it was cut.
- **Progress while copying onto a portable device** (RC-110-16): on Windows a file copied onto a
  phone over WPD/MTP is no longer spooled into a temporary file and then uploaded in one silent
  piece after the progress had already reached its end. The queue states the source file's size
  (`Vfs::open_write_sized`, new; the default is `open_write`, `TimeoutFs` and
  `testing::Forward` forward it), and `DeviceFs` starts the upload at once and feeds it from a
  bounded channel of four blocks (`device/upload.rs`): the job's progress is the upload's, a
  cancel takes effect per block, no temporary file is made, and a stream that ends short of or
  past its size, fails or is dropped is reverted on the device. A file written without a size,
  or while a download of the same device is open (a copy within one phone, which shares the
  device's one thread), is spooled as before. The upload takes the device's turn like any call.
  Linux (gvfs) is unchanged.
- **A phone as the copy target landed on the local drive** (RC-110-16): on Windows the copy
  dialog offered a phone panel's folder as a bare path (`\Internal storage\Download\`), which the
  engine read against the source panel's drive - F5 copied into `D:\Internal storage\Download`,
  creating it, and the next F5 found the file "already there" while the phone had nothing. A
  location on a portable device is now written `device://<device name>/<path>` (the drive bar's
  name, the device's id where two devices share it; `DEVICE_SCHEME`, `location_text`), in the
  path bar, the path prompt and the copy dialog, and `Engine::locate` reads it back onto that
  device (`locate_device`, opening it first unless a session is registered;
  `drive_not_found` for no device or several of that name, or with
  `drives.portable_devices` off). MCP's `ops_copy`/`ops_move` take it as a source or target.
  The fault dated from RC-100-61.

## [0.21.0] - 2026-11-08

### Added

- **A symbol for an own command** (RC-100-86): the own commands' form takes a symbol as a button
  of the button bar does - the file (`.png`, `.ico`, on Windows also an `.exe` or `.dll`), the
  icon's index, *Browse...* and a preview at the bars' size, read and kept by the button bar's
  `button_bar::symbols`; stored in `icon_path` and `icon_index` (migration 0027), which a button
  that runs the command shows.
- **Git status in the file lists** (RC-100-97): with `panels.git_status` (`off` by default,
  protected: only the person switches it on) set to `local` or `local_network`, a folder inside a
  git repository shows a letter at the right of each changed file's name (M, A, U, R, C), a dot on
  a folder with changes below it in the colour of its most important one, ignored entries dimmed
  (`panels.git_ignored`), and the branch with commits ahead and behind plus the files deleted in
  the panel's status line (`panels.git_branch`, the whole name in a tooltip); the column set field
  `git` says it as a word. rCommander looks for `.git` itself (`stat` only: outside a repository
  no process starts), never on servers, archives or devices; a WSL share runs the distribution's
  own `/usr/bin/git`, only while it runs (`rc_vfs::wsl::running_distros`). git (the `PATH`'s, or
  `panels.git_program`, protected) runs from 2.36 on, hardened against the repository's
  configuration: `--no-optional-locks`, `core.fsmonitor=false`, `core.untrackedCache=false`, every
  filter driver emptied through `GIT_CONFIG_COUNT`, 5 s and 16 MiB at most; after 300 ms of rest,
  one run per folder shared by both panels (`rc_engine::git`). `panel.git_status` (Read, MCP
  `panel_git_status`) reports what a panel knows and starts nothing; the fuzz target
  `git_porcelain` reads the answer.
- **Coloured code blocks in the Markdown preview** (RC-110-06): a fenced block whose tag names
  rust, json, yaml, toml, ini, sh/bash, python, js/ts, sql, c/cpp, PowerShell, xml/html or diff
  shows keywords, strings, numbers, comments, keys, tags and diff lines in the theme's `syntax.*`
  colours, live in light and dark; no tag or an unknown one stays plain. One table-driven lexer of
  rCommander's own (`viewer/code_lexer.rs`, no dependency) colours the blocks once with the parse,
  off the UI thread; a block over 64 KiB or a line over 4 KiB stays plain. The setting
  `viewer.markdown_code_highlight` (on) turns it off for files opened afterwards.
- **File watcher: panels read again when their folder changes** (RC-110-02): `panels.watch` (off
  by default, as Total Commander's `WatchDirs`) watches the folders of the two shown panels while
  they list a plain local folder, each alone - `notify` 8.2.1 (CC0-1.0; ReadDirectoryChangesW,
  inotify, FSEvents), a WSL share or a folder the system refuses polled by its time once a
  second. A panel is read with `panel.refresh` (cursor and selection kept) 200 ms after the last
  change, a flood at most once per max(1 s, twice the last reading); a full channel or a lost
  notice is one full reading, a listing still arriving is not cut short, a deleted folder is left
  for the nearest parent. Size, date and attributes only with `panels.watch_changes`, network
  drives only with `panels.watch_network`, `panels.watch_exclude` in TC's syntax (a new setting
  kind `drives`), `panels.watch_background`. `panel.toggle_watch` (`cm_SwitchWatchDirs`) in the
  palette, MCP `omitted`. A local or WSL shell back at its prompt after an entered line
  (`rc-term`'s `TermEvent::Returned`) reads the shown local lists too, also with the watcher off
  (`terminal.refresh_panels_on_prompt`, on; never for SSH). Coming back to the window skips a
  panel whose system watcher stayed quiet (RC-100-69).
- **Edit files on SFTP, FTP and FTPS servers** (RC-110-01): F4, Shift+F4, Enter and F3 with an
  external viewer on a server file fetch it as a job of the queue into `edit-<pid>-<random>` under
  the unpacked copies' root (0700) and open a watched copy; a save (seen within two seconds, two
  equal reads) is asked about - Upload / Not now, with the box "Upload changes without asking" -
  or uploaded at once (`remote_edit.upload`), the server's file checked against its baseline
  first (`remote_edit.check_server_changes`: Overwrite, Upload as copy, Not now; Upload anyway
  when gone), through a part file and a rename with its Unix mode given back; a link is followed
  to its file, several hard links or another owner write in place after a question; one upload of
  a file at a time. Enter refuses a file that would run as a program unless
  `remote_edit.open_programs`; Windows marks every copy with `Zone.Identifier`. At most 32 copies,
  the status bar's count opens the list "Server files being edited" (Upload now, Done). Quitting
  names the changed copies and keeps them ("Quit and keep changes"), the next start offers Upload /
  Discard / Later. MCP `remote_edits_list`; `file_open` on a server file is a read-only copy
  nobody watches; `remote_edit.upload`, `.skip`, `.close`, `.window` are the window's.
- **Total Commander's smaller panel functions** (RC-100-92): file filters - Ctrl+F10 all files
  (also lifts the quick filter), Ctrl+F11 programs (`filters.programs`; off Windows also files
  with an execute bit), Ctrl+F12 a mask - for files only, kept across folders and per tab
  (`tabs.filter_per_tab`), shown in the path bar, saved filters `filters.*`; the ignore list
  (`ignore_list.enabled`, `ignore_list.entries`, a new `SettingKind::MaskLines`) hides names,
  masks and paths in the lists, flat views, the search and the folder sizes, copies and moves leave
  them (`rc_ops::IgnoreRule`, `Queue::set_ignore`, `rc_ops::dir_size_without`), and
  `Engine::ignored_below` counts them for the delete question; the selection saved
  (`panel.save_selection`, Num / brings it back), written to and read from a file (UTF-8, UTF-16,
  ANSI) or the clipboard's text, missing names counted; `tabs.rename` (kept in every folder,
  stored, in workspaces) and `tabs.close_all` (asks first, `tabs.confirm_close_all`); the
  history list's quick search and the most visited folders (`dir_frequent`, migration 0031,
  `history.frequent_shown`, `history.open_frequent`); `panel.load_list` (a list file as a flat
  view). Every command has its MCP tool (group `panel_lists`, `tab_rename`, `tab_close_all`,
  `history_open_frequent`).
- **Compare by structure** (RC-100-41): plugin contract 0.6.0 adds the `compare-plugin` world -
  `status` (`ready`, `unlicensed`) and `compare(a, b)` answering a change list (path, column,
  added/removed/changed/moved, old and new value, lines) with a summary and notices. The host
  (`ComparePlugin`) links `host`, `source` and `settings`, refuses more than 10 000 changes
  (`plugin_compare_too_large`), cuts every text at 1024 characters, refuses counts below the list;
  conformance asks `compare_identical`. The engine (`Engine::structure_paths`) hands both files to
  the first enabled compare plugin claiming them, read whole up to the new setting
  `plugins.compare_limit_mib` (16 MiB), never a key file; the diff window adds the Structure view
  (changes filtered by kind, a click or Enter opening one at its line), not offered without a
  plugin or a licence, a note when over the limit or after a failure. MCP `files_compare` takes
  `mode = "structure"`. SDK template `plugin new --type compare`; the templates move to contract
  0.6.0.
- **Thumbnails view** (RC-100-89): Ctrl+Shift+F1 (`panel.set_view` `thumbnails`, Total
  Commander's `cm_SrcThumbs`, View menu, palette) shows a panel as a grid of tiles, a picture's
  thumbnail or the entry's icon over each name; the arrows go a tile or a line (`..` the first
  tile), a page its lines less one (`Engine::set_page_tiles`). Tiles of the pictures on screen
  and one line below are decoded off the UI thread with the Lister's limits (PNG, JPEG, GIF, WebP,
  BMP, ICO), two at a time, a tile scrolled away before its turn skipped; 64 MiB of them stay in
  memory, local ones on disk in the user's cache folder (`thumbnails.disk_cache`,
  `thumbnails.cache_mb`: PNGs named by a BLAKE3 hash, checked when read back, trimmed by age at the
  start, "Clear cache" on the settings' new Thumbnails tab). `thumbnails.size` (32 to 512, 96)
  is changed by Ctrl+wheel in steps (`panel.thumbnail_zoom`, MCP `omitted`). Files on servers,
  devices and in archives get tiles only with `thumbnails.remote` (up to 32 MiB, memory only);
  Explorer's thumbnails for other files on Windows only with `thumbnails.explorer` (off,
  owner 2026-11-07). MCP `panel_set_view` takes `thumbnails`.
- **Button bars** (RC-100-87): Total Commander's button bar under the menu bar - on at the first
  start with the bar "Default" (migration 0033, `button_bars`) - and the vertical one between the
  panels (off). A button runs a program with Total Commander's placeholders, internal rows or an
  own command `em_` (the own commands' model, `button_bar.run`), or opens a sub-bar as a menu;
  symbols from `.png`/`.ico`, on Windows `.exe`/`.dll` by index (`ExtractIconExW`); without
  one, an own command's button shows the own command's symbol and a button of rCommander's
  commands a Fluent glyph of the app's icon font (Reread, the views, Pack, Unpack, Find files,
  Quick View, Synchronize and others); text only where no icon exists, the tooltip always; `»`
  for what does not fit. Alt+Shift+F11 and Alt+Shift+F12 give a bar the keyboard; a right click
  or Shift+F10 opens a button's menu (Change, Delete, Insert button, Edit bar). Files dropped on
  a program's button follow its parameters (quoted, the batch-file check); Shift and a drop on a
  bar make a new button. Configuration > Button bar... edits the bars and
  imports a `.bar` file with its sub-bars after a preview. Sub-bars must exist, open no bar above
  them and nest at most 4 deep; at most 64 bars of 128 buttons. MCP: `button_bars_list`,
  `button_bars_get`, `button_bars_run` (files, parameters or a command that starts as
  administrator or asks are the person's); the rest is the window's. The drive buttons, the
  command line and the status bar can be hidden too (`appearance.drive_bar`,
  `appearance.command_line`, `appearance.status_bar`, the View menu's `view.toggle_bar`).
- **Portable mode** (RC-100-95): a marker file `rcommander.portable` beside the program makes
  `data/` beside it the data folder - database, plugins, backups, MCP instance file, the update's
  journal and copies, zsh's integration (`rc_db::location`, set once in `main` before the
  update's recovery). The marker is passed over, with a notice in the status line, for a package
  manager's installation, a folder the process cannot write, a network drive (UNC or a remote
  letter), a `data` that is a link or junction, and on macOS. The database dialog's "Make this
  copy portable..." (`app.make_portable`, `GuiOnly`, MCP `omitted`) asks first, writes a checked
  copy of the database and the installed plugins into `data/`, never over a database there, and
  the marker last, then offers the restart. The About page and `app.about` name `data_dir` and
  `portable`. In a portable folder Unix modes are tried, a file system without them is a warning
  in the error log. The update's switch keeps `data/` and the marker; `scripts/lib/package.sh`
  (`rc_package_unportable`) refuses a package that carries either.
- **Internal file associations, Alt+F3 and Shift+F3** (RC-100-91), as Total Commander has
  them: rules by file type (a mask, `|` excludes), each with a description, a symbol, `open` -
  what Enter and a double click run before the system's association - and up to 16 named commands
  that head the context menu marked "(internal)", every one a command of RC-100-86's model. The
  first matching rule counts, an archive only by a mask naming its extension, folders never;
  "Load extra commands from all matching types" adds the others' commands to the menu. A program
  needs a file parameter (`%1` the file, `%2` every marked file, or `%N`, `%S`, `%L` ...;
  `association_needs_file_parameter`). The protected settings `files.associations` (JSON, at most
  256 rules, 64 KiB), `files.associations_enabled` and `files.associations_all_matches` on the
  Programs page; the window "Internal associations..." (File menu, the Programs page, the
  palette: `file.associations`, `GuiOnly`) edits the rules in their order (Ctrl+Up, Ctrl+Down).
  `file.run_association` runs a named command (`Exec`, MCP `omitted`); MCP's `file_open` follows
  the rules and is `GuiOnly` where the file's rule starts as administrator, asks for its
  parameters or runs a row stricter than `exec`. F3 and F4 do not use them, as in Total
  Commander. Alt+F3 opens the other viewer (Lister while `files.viewer` is set, else the system's
  program), F3 with marked files lets N and P step through them only
  (`viewer.step_through_selection`, on), Shift+F3 shows the file under the cursor alone.
- **Copy and move with a rename mask** (RC-110-04): a wildcard in the last part of the F5 or F6
  target renames every entry by Total Commander's copy mask (`rc_rename::apply_target_mask`) -
  `target\*.bak` changes the extension, `?` takes the old name's character at its place, `*`
  its rest, `**` all of it, `*?` starts it again; name and extension apart at the last dot.
  F5 and F6 offer `<other folder>\*.*` with the cursor before the mask; Shift+F5 on several
  selected entries opens with `*.*`, and Shift+F6 on two or more opens the rename dialog with
  `*.*` (`rename.selection_dialog`, on; off keeps the editor in the list). Every name is worked
  out first and the entries go as one batch of `CopyAs`/`MoveAs`, so "for all" holds for every
  one; refused before anything runs: two entries on one name (`mask_collision`, both named), a
  name a file system refuses (`invalid_name`), a copy beside itself that keeps its name or a
  rename that changes none (`mask_unchanged`), a rename onto another entry's old name
  (`mask_chain`, Ctrl+M orders such chains), a mask into an archive (`mask_into_archive`) and a
  wildcard in the folder (`invalid_name`). MCP `ops_copy`/`ops_move` take `rename_mask`; the
  write guard judges the masked names.
- **Find duplicate files and disk usage** (RC-100-98). Find files' Advanced tab has "Find
  duplicate files" with same name, size and contents (`SearchQuery.duplicates`,
  `search/duplicates.rs`: BLAKE3 over the first 64 KiB, then the whole file, only among files of
  one size; a hard link is no copy; the MCP read guard's files are never read); the hits show a
  line before each group, and "Feed to listbox" hands the panel each file's group
  (`panel.feed_paths` `groups`, `FlatSource::Duplicates`). Num+ over such a result opens "Select
  duplicate files" as Total Commander has it (`panel.select_duplicates`: by mask, date, size or
  folder, leave one per group by three criteria; OK, Apply, Cancel). Ctrl+Shift+L opens the
  disk-usage window (`files.disk_usage_dialog`): the folder's subfolders by size with share, files
  and folders, filled every 200 ms while `Engine::start_disk_usage` walks (`disk_usage.rs` over
  `rc_ops::walk_usage`, the size count's walk with a visitor), Enter, Backspace, Ctrl+Enter into
  the panel, Ctrl+R, Escape stops; the largest files go to the panel with "Feed to listbox".
  Settings `disk_usage.size` and `disk_usage.largest_files`. MCP `files_find_duplicates`,
  `panel_select_duplicates`, `files_disk_usage`; `files.disk_usage_dialog` omitted.
- **Certificates and keys in Lister and Quick View** (RC-110-08): built into the viewer, not a
  plugin (owner 2026-11-08: decision 8, `rc_mcp::sensitive_path`, hands `.pem`, `.key`, `.p12`,
  `.pfx` and `.ssh/` to no plugin, and stays). The new crate `rc-cert` (x509-parser 0.18, no new
  crate in the lock) takes apart PEM (bundles of several blocks), DER and OpenSSH certificates,
  requests and keys and `authorized_keys` lines with their options; `rc_engine::viewer::cert`
  reads a file the built-in viewer opens by extension, OpenSSH's names or a `-----BEGIN` start,
  and the window (`app/viewer/cert.rs`, `cert_words.rs`) shows the report in the interface's
  language as text - held in memory and read by the Lister through
  `rc_engine::viewer::memory_text`, a read-only one-file backend, nothing written to a disk - and
  on 7 as a tree: subject,
  issuer, serial, validity, SAN, key usage, EKU, basic constraints, key, signature algorithm,
  SHA-1/SHA-256 fingerprints, SKI/AKI. Checks as OK/INFO/WARN/ERROR lines: validity at the
  system clock with `viewer.cert_expiry_warning_days` (default 30), the chain inside the file by
  names and key identifiers (order, self-signed root, CA flag, missing issuer), a private key
  against the certificates and requests (canonical SubjectPublicKeyInfo compared), weak keys
  (RSA < 2048, DSA, small curves) and signatures (SHA-1, MD5). Private key material is never
  shown and an encrypted key never decrypted; signatures are not verified and PKCS#12 is named as
  not supported. At most 4 MiB and 2000 objects; `viewer.certificates` (on) switches it off; the
  fuzz target `cert_viewer`.

- **To-do lists coloured in the Lister and Quick View** (RC-110-07): the bundled markup viewer
  0.2.0 reads TaskPaper's and PlainTasks' plain text (`.todo`, `.taskpaper`): projects, tasks by
  their open, done or cancelled mark, tags `@name(value)`, the date tags (`@done(26-05-10
  14:15)`, `@due`, `@started`, `@created` and their kin) with the date apart from the tag, and a
  task done or cancelled dimmed (`plugins/markup-viewer/src/lexer/todo.rs`).
- **Themes tab: a theme's context menu and where it is used** (RC-110-09): a right click on a row
  of the theme list, or Shift+F10 and the context-menu key while the list has the focus ring (or
  no control has it), opens a menu for that theme - "Use for the light mode" or "... dark mode"
  (its own mode) and on Windows "Use for <distribution> (WSL)" for each WSL distribution found,
  checked where it is used already, then Edit..., Duplicate, Rename and Delete under the buttons'
  rules. A "Use for" edits the draft as that environment's pick list does (OK or Apply stores it);
  the pick lists stay. Each row shows tags of the environments that use the theme (three, then
  "+n" with the whole list in a tooltip). The menu is the file list's own (`MENU_WIDTH`, card,
  keys, `menu_letter`), measured under its row in the scrolled tab. No new command or setting.
- **A symbol collection for own commands and bar buttons** (RC-110-10), as Total Commander
  brings `WCMICONS.DLL`: 467 Fluent UI System Icons (MIT, same pinned upstream as the app's icon
  font) in nine categories as a second font, `rcommander-symbols.ttf` (102 KiB), written by
  `scripts/icon-font.sh --symbols` with its table (`rc_engine::user_commands::symbols`);
  `--check` in `check.sh --preflight`. An own command's `icon_path` or a button's symbol names
  one as `rc-symbol:<name>` (no migration), drawn in the theme's text colour at the bars' size;
  a name the collection does not have shows the button's text, and `usercmd.save` and
  `button_bar.save` refuse it. "Choose symbol..." beside Browse... in both forms opens the picker:
  search over names and English keywords, recently used (from the stored commands and bars),
  all and the categories, a grid at the bars' size, a preview with the tooltip, keyboard only.
  The MCP list tools name the form; no new command.

### Changed

- **Dependencies current for 0.21.0**: zip 9.4.2 and notify 8.2.2 (the semver-compatible updates); `cargo deny`
  clean.

### Fixed

- **`%VAR%` in the path bar and `cd`, compatibility junctions followed** (RC-100-92), as in
  Total Commander: `%LOCALAPPDATA%\x` typed into the path bar or after the command line's `cd`
  goes there (the known folder variables of the Total Commander import, any other `%NAME%` stays
  as typed); entering a junction or link whose listing is refused (`Anwendungsdaten`,
  `Application Data`) shows its target instead of "access denied" (`commands/denied_link.rs`,
  one step, Windows only).
- **Bundled plugins built against contract 0.5.0** (RC-100-38, RC-100-99): plugin contract 0.5.0
  left the bundled viewers' manifests at 0.4.0, so their components imported
  `rcommander:plugin@0.5.0` under a 0.4.0 manifest and packaging refused them
  (`plugin_denied`); every bundled viewer now names 0.5.0, each released one a patch version up.
  Contract 0.6.0 (RC-100-41, the compare world) followed in the same release, so they name 0.6.0.
- **The certificate question no longer says FTPS for an inventory source** (RC-100-40): its
  title and the changed/expired errors name a TLS certificate of the server, as an inventory
  over HTTPS asks the same question.
- **SVG viewer: a refused file shows its reason again**: the plugin's failure codes carry its
  id, as the texts in `locales/en.json` do; it reports them as 0.1.6.
- **winget: older `New package:` pull requests are closed too** (RC-100-85):
  `scripts/winget-supersede.sh` also reads komac's title `New package: degoya.rCommander version
  X`, which it gives every pull request while the package is not yet in `microsoft/winget-pkgs`;
  so the new pull request is found without komac's log and the older ones are closed with
  "Superseded by #<new>" (at 0.20.0 none was).
- **File watcher on macOS: a growing file no longer reads the panel without
  `panels.watch_changes`** (RC-110-02): FSEvents keeps a path's flags together, so a write to a
  file created a while ago still arrives as a creation; a creation notice for a name the panel
  already lists now counts as a change of content (the listing is searched only while no
  reading waits).
- **Code in the Markdown preview is monospaced, Ctrl+A takes the whole text** (RC-110-06): iced's
  `markdown` gives each span of a fenced code line the prose font, which beat the code font of
  the `rich_text` around it, so code blocks drew in the interface font; their lines now draw in a
  style whose font is the code font (`markdown_view::code_style`), and code - blocks and inline -
  takes the viewer's font only when it is monospaced, else the theme's (`code_font`). The text
  view's read-only editor holds one page, so its Ctrl+A selected that page and Ctrl+C copied it:
  Ctrl+A now selects the whole text (kept while scrolling, ended by a click or a search hit) and
  Ctrl+C reads and decodes the file off the UI thread, up to 4 MiB
  (`error.viewer_copy_too_large` above); the focused editor hands both keys to its Lister
  (`viewer/copy.rs`). The binary and hex views keep copying their page; the preview's Ctrl+A
  already took every block (now tested end to end).
- **Find files searches archives and asks Everything** (RC-100-93). "Search archives" on the
  General tab (`search.archives_default`) enters zip, 7z and tar files (plain, gzip, xz, bzip2,
  zstd) on the machine's own drives like folders - one level below their folder, each opened as
  an archive backend of the search's own within the archive limits and
  `archive.decoder_memory_mib`; never an archive inside one, a password-protected entry or a bomb
  skipped while the search goes on; off with a tooltip in a panel on a server or in an archive.
  Hits show as `archive.zip › path`; Go to file opens the archive at the hit, Feed to listbox
  feeds the hits of one archive into it, else the archives themselves beside the other hits.
  MCP `files_search` takes `archives`; an archive the read guard keeps is never opened. On
  Windows the "Everything" box (or `ev:` before the masks; `search.everything`) takes the
  candidates from Everything 1.4 or later through its IPC window (`WM_COPYDATA`, a message-only
  window on a blocking thread, 10 s limit, the answer parsed with every offset checked, fuzz
  target `everything_reply`); exclusions, filters, depth and text stay rCommander's, a regex or
  an archive search walks the folders, and Everything is never asked over MCP.
- **Changing an archive: F5 into it, F8 inside it** (RC-110-05). With the inside of a zip, 7z or
  plain tar in the target panel, F5 (F6: move to archive) opens the pack dialog in its add mode -
  the archive's format fixed, the folder the other panel shows as the target - and F8, Delete
  and their Shift forms inside an archive ask "delete N entries from <archive> for good". Both
  run the new queue job `JobKind::ArchiveUpdate` (`rc-ops` `update/`): never in place - the new
  archive is written beside the old one, read back (`archive.verify_after_update`, on), and
  renamed onto it only when the old one is unchanged (`archive_changed`) and its reading sessions
  are let go (`archive_in_use`); a cancel, a failure or a crash leaves the old archive byte for
  byte. Kept zip entries are copied raw (no inflate, CRC and sizes kept, the comment kept), tar
  entries with their extension headers byte for byte, 7z blocks raw; a 7z block that loses an
  entry is decoded under `archive.decoder_memory_mib` and encoded again. Entries are removed by
  the index the archive lists them by, so a cleaned name never stands for another. Refused with
  codes of their own: compressed tars and single compressed files (`archive_not_modifiable`, as
  Total Commander), self-extractors and sparse tars, encrypted archives (`archive_encrypted`, no
  password to write), archives inside archives or on servers (`archive_not_local`), a read-only
  file (`archive_file_read_only`), too little room (`not_enough_space`). Engine `archive.add`
  (destructive with `delete_sources` or an overwrite) and `archive.delete` (destructive), MCP
  `archives_add` and `archives_delete`; `ops.*` inside an archive keep refusing, now naming F5
  and F8. RAR stays unread: the UnRAR crates are banned in `deny.toml` (their licence forbids
  what GPL-3.0 must allow).
- **Compare by content: edit mode and external compare tool** (RC-100-94). The diff window
  edits by lines, after Total Commander's edit mode: F6 or Alt+M switch it, a cursor marks a
  row and a side (Ctrl+Left/Ctrl+Right), Enter edits the line in a field, Insert and Delete add
  and remove lines, Alt+Right/Alt+Left and the buttons Copy ->/Copy <- copy the cursor's block
  of differences, Ctrl+Z/Alt+Backspace undo (up to 1000 steps), Ctrl+Y redoes, Ctrl+S saves;
  closing or comparing again with changes asks Save/Discard/Cancel, a file changed on disk
  Overwrite/Reload/Cancel. The engine's `compare::edit::EditSession` holds the text,
  `text::encode` writes it back in its encoding, byte order mark and line endings; a side is
  edited only up to 4 MiB, outside archives and when it writes back byte for byte. A local file
  is saved through a temporary file beside it (`rc_ops::temp_name::save_path`), a server file
  in place. `compare.by_content` (Exec; Ctrl+Shift+F3, the menu, the overwrite question's
  Compare, a sync row) starts the protected setting `compare.external_tool` with
  `compare.external_args` (`"%1" "%2"`, one argument per word, no shell), files on servers and
  in archives as read-only temporary copies; without one, and with Shift held at the click, the
  diff window. `compare.apply_blocks` (Write) and the MCP tool `files_compare_apply` copy blocks
  of a `files_compare` answer, whose sizes and new `left_modified_unix`/`right_modified_unix`
  they expect, behind the write guard. New setting kind `Arguments`.
- Folder trees as in Total Commander (RC-100-88): Ctrl+F8 shows the folder tree of a panel's
  drive in its place (`panel.show_tree`, MCP `panel_show_tree`), and the other panel follows the
  tree's cursor after a 300 ms pause or, with `tree.open_on_enter`, after Enter; Ctrl+F1, Ctrl+F2
  and a drive change show the files again. Ctrl+Shift+F8 turns the separate tree beside the
  panels off, to one for the active panel and to one beside each (`panel.cycle_separate_tree`,
  `panels.separate_tree`), its width dragged at its edge (`panels.tree_width`); it follows its
  panel's folder and leads it, Shift+Tab moves the keyboard between a list and its tree. Alt+F10
  opens the tree dialog (`DialogWindow::Tree`), Enter sends the active panel to the folder
  chosen. Every tree is lazy - a folder lists its sub-folders when it unfolds, never a drive
  scan, no `treeinfo.wc` -, on local drives, shares, WSL, archives, SFTP, FTP and devices; the
  engine keeps the levels read (`Engine::tree_children`, at most 50 000 folders, a level at most
  100 000) and reads a folder again after its panel was read again or on F2. Keys: the arrows,
  Right/Left unfold and fold, typed letters jump among the folders read; no file operation from a
  tree yet. View menu, palette rows, settings in four languages.
- **Multi-rename: Total Commander's remaining placeholders, name lists and the next step**
  (RC-100-96): `[S]`, `[f]`, `[I]`/`[I0]`, `[Caa+1]`/`[CAAA]`, `[C+1/100]`, `[T2]`/`[T3]` with
  offsets (`[T1+60m]`), `[d]`/`[t]` in the local format, `[X]`/`[X+]`, `[B0]`...`[B9]` and
  `[B+0]`...`[B+9]`; the wildcards `*` and `?` in the plain search; names from a file or the
  clipboard and "Edit names" in `files.editor` on the dialog's "More..." row (Alt+M, Shift+F10),
  the masks locked meanwhile; F5 moves on to the next step, and Undo goes back step by step
  (`multi_rename.next_step`, MCP omitted). `multi_rename_preview` and `multi_rename_apply` take
  `clipboard`, `opened_at`, `changed_at`, `date_format`, `time_format`, `new_names` and the case
  `title`. `[R]` stays unknown: Total Commander has no such placeholder.
- **SSH jump hosts and local port forwards** (RC-110-03). An SSH connection names a saved SSH
  connection as its jump host (`connections.jump_id`, migration 0028), which may name its own,
  at most four hops (`MAX_JUMPS`); the repository refuses a cycle, a longer chain, a jump host
  that is not SSH and the delete of one in use (`jump_cycle`, `jump_chain_too_long`,
  `jump_needs_ssh`, `connection_is_jump_host`) inside the write's transaction. A session is set
  up outermost first over `direct-tcpip` channels (`rc_remote::SshSession::connect_via`); every
  hop checks its host key under its own name (the question says "hop 1 of 3: bastion", a
  changed key stops the chain before any secret), logs in with its own secrets and keeps its own
  keepalive; the jump sessions belong to the target's, a failure is `EngineError::Hop` with the
  hop's code. Over MCP a new jump host is an endpoint change (`endpoint_change_needs_gui`).
  Local forwards (`connection_forwards`, at most 32 per connection): listed, saved and started
  in the connection manager, carried over the pooled session per connection (at most 64 at
  once), started with the session (`auto_start`, never by an agent's connect), stopped by
  Ctrl+Shift+F; `ssh.forwards_lan` (off, protected) guards every address but loopback
  (`forward_bind_refused`), `ssh.forward_reconnect` and `ssh.forwards_in_status_bar` ("Forwards:
  n"). Commands `forwards.list`, `.stop`, `.stop_all`, `.delete` with MCP tools; `forwards.save`
  and `forwards.start` are `GuiOnly`. The ssh_config import sets `ProxyJump <alias>` as the jump
  host and takes `LocalForward` from the window (a LAN bind lowered to loopback); an export
  carries jump hosts by their marks and the forwards.
- **A host process for Total Commander's plugin DLLs, as a spike** (RC-100-02, ADR 0004
  proposed): the new crate `rc-tc-host` with the internal protocol (length-prefixed frames,
  JSON-RPC 2.0 control, raw data streams under a 1 MiB credit window), the host's request loop
  over a `TcPlugin` trait, the bridge on rCommander's side that checks every answer as outside
  data (unsafe entry names left out and counted, sizes and preview bounds held, a violation
  spends the bridge and kills the host), and the start with a cleared environment and a private
  staging folder. The binary `rc-tc-host <dll> <staging>` loads one 64-bit WCX (list, extract)
  or WLX DLL (`ListGetPreviewBitmapW`) on Windows - the crate's only `unsafe` - and is a stub
  elsewhere; a 32-bit DLL is refused before a start. No crate links it yet, nothing a user sees
  changes; the measurements with real plugins on Windows are open.
- **PAM systems lend a connection's secret** (RC-100-38): plugin contract 0.5.0 adds
  `checkout(id, field, reason) -> lease` and `checkin(lease-id)` to `interface secrets`, asked
  only of a source whose manifest says `[secrets] checkout = true`; 0.3.0 and 0.4.0 sources run
  unchanged, the SDK templates move to 0.5.0. The engine checks the secret out at connect,
  holds the lease in memory for the session (its value on the scrub list) and gives it back when
  the SSH session ends - closed, idle or lost -, at `connections.disconnect`, after an SSH test or a
  failed SSH login and when the window ends; an ended lease is lent anew. A system that wants a
  reason fails the connect with `secret_source_reason_needed`, the connection manager opens on
  the connection with a reason field, and `secrets.checkout_reason` (`GuiOnly`, MCP omitted)
  hands it to the next checkout; the setting `vault.checkout_keep_reason` (on) keeps it until
  rCommander ends. `secrets.sources` says which source lends.
- **An inventory's HTTPS address gets the certificate question** (RC-100-40): it is checked with
  the FTPS certificate trust (`rc-remote`'s `HttpsTls`), so a self-signed certificate becomes the
  certificate question, never an unchecked connection. An inventory plugin that answers
  `unlicensed` is named so in the window (`inventory_unlicensed`).
- **SSH login with OpenSSH user certificates** (RC-060-09): a key imported into the vault takes
  the `<key>-cert.pub` beside it along (`rc_remote::certificate`: one line of at most 16 KiB, a
  user certificate that certifies the key, else `ssh_certificate_invalid` or
  `ssh_certificate_key_mismatch`), stored in clear beside the key with what the window and MCP
  show of it - key id, serial, principals, validity, the CA's fingerprint (migration 0030,
  `rc_db::KeyCertificate`, `StoredKey::certificate`); a key file brings the one beside it to the
  login. The login offers a key's certificate before the key, from the vault, beside the file or
  from an SSH agent (agent certificates were skipped until now), through russh's
  `authenticate_certificate_with` with a signer of its own so an RSA certificate signs with the
  hash it names; a certificate outside its validity is not sent (`ssh_certificate_expired`,
  `ssh_certificate_not_yet_valid`), a refused one leaves the key to try alone, and a refusal whose
  principals leave the user out says so (`ssh_certificate_principal`). `AuthUsed` carries the
  certificate's key id. The connection form shows key id, principals and validity under the
  stored key, an expired certificate in red. Setting `ssh.certificates` (on, protected). The
  test server takes a CA (`ServerOptions::user_ca`), and on Unix a test agent holds certificates
  (`testkit::cert_agent`); the fixtures' test CA signed the certificates of
  `tests/fixtures/certs`.
- **Column sets and the comments view** (RC-100-90), Total Commander's custom columns: a column
  set is the file list's own columns - 1 to 16, each a field (`name`, `ext`, `size`, `packed`,
  `modified`, `created`, `accessed`, `attributes`, `rights`, `owner`, `group`, `comment`) with a
  title, a width of 24 to 640 and an alignment - and 0 to 32 folder masks, at most 64 sets
  (migration 0029, table `column_sets`, the spec as versioned JSON of at most 16 KiB, checked in
  the engine and over MCP). `ListMode::Custom { set }` shows a set, `ListMode::Comments`
  (Ctrl+Shift+F2, `panel.toggle_comments`, `cm_SrcComments`) name, extension and the
  `descript.ion` comment; the folder's comments are read only while the mode shows a comment
  column, after the listing and outside the lock, and again on F2 and `file.set_comment`. A
  panel entering a folder a set's mask matches shows the set (`columns.auto_switch`, on;
  `panel.toggle_auto_columns`), elsewhere `columns.auto_default` decides (`unchanged`, `full`,
  `brief`); a view chosen by hand stays until a folder of another set; a deleted set leaves the
  full view. `SortKey::Created`, `Accessed` and `Comment`; `Entry.accessed` filled locally and
  over SFTP (`atime`). The window: the set's columns in the header and the rows, the name first,
  a set's width dragged and kept in the set, a right click on the header for the menu of the
  views, Settings > Appearance > Columns (sets, editor, masks, the two settings), a palette row
  per set, View > Comments, Automatic column sets, Column sets.... MCP: `column_sets_list`,
  `_get`, `_create`, `_update`, `_rename`, `_move`, `_delete`; `panel_set_view` takes `custom`
  with `set` and `comments`, `panel_sort` the new keys.
- **Documents, media and photo EXIF in the Lister and Quick View** (RC-100-99, stages 1 to 4).
  `plugins/pdf-viewer/` (`rc-plugin-pdf-viewer` 0.1.0, hayro 0.9) gives a PDF's text page by page
  and its information, page count, version, encryption and page size as a tree; at most 64 MiB,
  an empty user password opens, another is the notice `password_required`. `plugins/office-viewer/` (`rc-plugin-office-viewer`
  0.1.0) shows the text of `docx`, `xlsx`, `pptx` and their macro variants - paragraphs and tables,
  sheets in workbook order with shared strings and cached formula results up to `sheet_rows`
  (1000, 10000, 100000), slides in presentation order - and their properties, sheets or slides as
  a tree; the zip is read through its own bounded reader (10 000 entries, 64 MiB and a ratio of 500
  per part, counted on the inflated bytes), parts only through their relationships, never a `*.bin`
  part or an external target. `plugins/media-viewer/` (`rc-plugin-media-viewer` 0.1.0) gives the
  duration, codecs, tracks and tags of audio (lofty 0.25: mp3, flac, ogg, opus, m4a, wav, aiff,
  ape, wv, aac) and video (readers of its own for ISO base media and Matroska: mp4, m4v, mov, 3gp,
  mkv, webm) as a tree and as text, an embedded PNG or JPEG cover as the picture (`cover`), and the
  EXIF of TIFF, HEIC and camera raw photos (kamadak-exif); no `max_size`, every read and size
  bounded, a crafted size ends in `bad-data`. JPEG, PNG and WebP keep the built-in image view, which
  now offers their EXIF as a second view, a tree of groups and fields on **7** (setting
  `viewer.exif`, on); `file.properties` and MCP `files_properties` name camera, lens, capture time,
  exposure, size and position (`rc_engine::viewer::exif`: the EXIF block alone, at most 64 KiB and
  256 fields), and the properties dialog (Alt+Enter) shows them.
- **Own commands, the Start menu and starting as administrator** (RC-100-86), as Total Commander
  has them: own commands `em_<name>` (migration 0027, tables `user_commands` and
  `start_menu_items`, both durable, 512 rows each, 8 levels, 4096 characters a field) are a
  program with parameters, start folder, window and elevation, keymap rows or `cm_*` names run one
  after the other (`user_commands/tc_names.rs`), or another own command (at most 8 deep,
  `user_command_recursion`). TC's placeholders `%P %N %T %M %O %E %S %R %% %Q %Y`, the list
  files `%L %F %UL %UF %WL %WF` in a folder of the user's own that lives until rCommander ends or
  starts again (`unpacked.rs`), `?` in front asks for the parameters in a dialog. Programs start
  without a shell, found on the search path and never in the panel's folder; on Linux and macOS
  the parameters are split into words before the values go in, on Windows a batch file gets no
  value with `% ^ & | < > "` (`user_command_unsafe_argument`). `*` in front of a command line,
  and "Run as administrator" of an own command, start through `ShellExecuteExW` with `runas`
  (`commands/elevate/`, Windows only; elsewhere `run_as_admin_unsupported`, nothing starts); a
  folder on a mapped drive goes as its UNC path. New menu "Start" after "Configuration", one
  window with the tabs "Own commands" and "Start menu", palette rows, keys `em_<name>` and
  `start:<id>`, the import of `usercmd.ini` and `wincmd.ini [user]`. Commands `usercmd.*` and
  `start_menu.*`; MCP `user_commands_list`, `start_menu_list`, `user_commands_run`,
  `start_menu_run`, a run that starts as administrator, asks or gets its parameters from the
  caller `GuiOnly` (`ESCALATIONS`).
- **macOS: kept server edits are offered again, stale copies cleaned up** (RC-110-01): whether
  the process of an edit or unpacked folder still runs was read from `/proc`, which macOS lacks,
  so every such folder counted as running - a change kept at quit was never offered at the next
  start and the copies of ended runs stayed. It is now signal 0 to the process, as on Linux; the
  remote-edit tests run on Windows with Windows program paths and without an `a:b` file on the
  memory server.
- **`.env` and the other credential files coloured in the Lister** (RC-110-07): the config
  viewer claims `.env` and `.env.*` (RC-100-80), but the read guard knows them as credential
  files and hands them to no plugin (decision 8), so they always showed plain - as did `.npmrc`,
  `winscp.ini`, `wcx_ftp.ini`, `rclone.conf`, `.cargo/credentials.toml`, `logins.json`,
  `credentials.tfrc.json`, `.docker/config.json`, `gh/hosts.yml` and FileZilla's site files. The
  built-in viewer now colours them in process (`app/viewer/credentials.rs`, a document of the
  view `highlighted` like a photo's EXIF) with the bundled config, JSON, YAML and XML viewers'
  crates linked natively: their tokens of the file's own lines, no plugin runtime, nothing
  written. UTF-8 up to 1 MiB; `plugins.viewer_token_colors` switches it off.

## [0.20.0] - 2026-11-07

### Added

- **Two bundled viewers: HCL and schemas** (RC-100-83, part A), each built as the C-family
  viewer is (one streamed pass, a line index within 16 MiB, `highlighted` only, nothing granted,
  the setting `encoding`, locales en, de, fr, es, native unit tests, the 100 MiB case
  `#[ignore]`d). `plugins/hcl-viewer/` (`rc-plugin-hcl-viewer` 0.1.0) for Terraform's `.tf` and
  `.tfvars` and `.hcl`: block types and labels, attribute names, quoted templates whose `${...}`
  and `%{...}` sequences are lexed as code (nested templates, strip markers), heredocs
  `<<EOT`/`<<-EOT` over lines with their markers, `for` expressions, directives, functions, type
  constraints, `#`/`//`/`/* */` comments; a quoted template its line leaves open shows its quote
  `invalid`. `plugins/schema-viewer/` (`rc-plugin-schema-viewer` 0.1.0) for Protocol Buffers
  (`.proto`) and GraphQL (`.graphql`, `.gql`, `.graphqls`), the language by the extension: a pass
  over code per language beside shared strings, numbers, block comments and block strings;
  declared types, `rpc` and operation names, field types and `map<K, V>`, field, option and
  argument names, `$variables`, `@directives`, fragment spreads. The C-family lexer of RC-100-82
  is not shared: GraphQL is not C-like, and Protobuf needs none of that lexer's machinery
  (reasoned in the schema viewer's README).

- **One-time codes for the SSH login** (RC-060-08): an SSH connection keeps a TOTP seed in the
  vault (secret kind `totp_seed`, migration 0025; pasted as an `otpauth://totp/` link or a bare
  Base32 secret, checked before it is stored, `totp_seed_invalid`). A `keyboard-interactive`
  question its pattern matches - default `(?i)verification code|one-time|otp|token`, per
  connection `totp_prompt` in the session settings - is answered with the RFC 6238 code of that
  moment (SHA-1, SHA-256, SHA-512, 6 to 8 digits), the password with it in the same login, as
  Google Authenticator's PAM module asks; without a seed, or with the new setting
  `connections.totp_autofill` (on, protected) off, the question stays unanswered as before. The
  login-script step `send_totp` types the code for a server that asks after the login. Seed and
  code never reach a log line, an event, an MCP answer or `Debug`; MCP sees `has_totp_seed`
  only, and a script with `send_totp` is the window's (`gui_only`), like `send_secret`. The code
  from a password manager (RC-100-33's field `totp`) is not wired yet.

- **Server inventories as a plugin kind** (RC-100-39): plugin contract 0.4.0 adds the
  `inventory-plugin` world, whose `list` answers the hosts of NetBox, Proxmox or another system.
  The connection manager gets an Inventories page: a source names the plugin, the address it
  reaches and the plugin's API token, kept in the vault; a sync - previewed before the first -
  keeps one folder of connections in step, matched by the inventory's id, name, address, port
  and folder written over, credentials, login script and drive-bar mark left alone, a host that
  left marked and never deleted. The answer is checked as hostile input (at most 10 000 hosts,
  no control character, no `.` or `..` in a folder path, port 0 refused, an address a host name
  or IP address). The plugin never sees its token: it writes `{{secret:<slot>}}` into a header
  and the host fills it in on the way out, to the confirmed address only, and masks it out of
  the plugin's log, failures and answers. Setting `inventory.refresh_minutes` (60, 0 = by hand);
  MCP `inventory_sources` and `inventory_refresh`; `rcommander plugin new --type inventory`. The
  host still runs plugins built against 0.1.0 to 0.3.0; the bundled viewers are rebuilt against
  0.4.0, one patch version up each.

- **Bundled viewers for Ruby, Perl, Lua and VBScript, for reStructuredText, LaTeX and BibTeX,
  and Visual Studio solutions** (RC-100-83, part B), each built as the C-family viewer (one
  streamed pass, a bounded line index, `highlighted`, nothing granted, the setting `encoding`,
  locales en, de, fr, es). `plugins/script-viewer/` (`rc-plugin-script-viewer` 0.1.0) for `.rb`,
  `Gemfile` and `Rakefile` (by `[match] names`, `min_app_version = "0.19.0"`), `.pl`, `.pm`,
  `.lua`, `.vbs`: a lexer per language over a shared cursor - Ruby's `=begin`, `%` literals,
  symbols, hash keys and `#{...}` interpolation lexed as code, Perl's POD, quote-like operators
  with any delimiter and interpolated variables, heredocs and `__END__` in both, Lua's long
  brackets at their level, VBScript's keywords in any case, `Rem`, `""` and dates.
  `plugins/markup-viewer/` (`rc-plugin-markup-viewer` 0.1.0) for `.rst`, `.tex`, `.sty`, `.bib`:
  every line is lexed with the next beside it, so a reStructuredText title is known by its
  underline in both passes; directives, literal blocks and inline markup; LaTeX commands, math
  (a blank line ends it, `invalid`), environments, labels, citations and verbatim environments;
  BibTeX entries, keys, fields and values over lines. The config viewer 0.3.0 reads `.sln`
  (`Format::Solution`): blocks, project and section names as the tree's nodes, GUIDs, versions.

### Changed

- **Dependencies current for 0.20.0**: the semver-compatible updates (rmcp 3.9, zip 9.4,
  uuid 1.29.1, toml 1.2.1, flate2, cc and smaller ones); `cargo deny` clean.

- **One button installs an update, and updates install when quitting by default** (RC-100-84):
  on a portable installation "Install and restart" can be pressed as soon as a package is
  offered - without the download it downloads first (the page shows the progress and "Installs
  and restarts as soon as the download is complete and checked") and installs by itself once
  the download is verified, also when the settings were closed meanwhile; a busy queue holds it
  back as before, a failed download drops it. The separate "Download" button is gone there; an
  unknown installation keeps "Download" as its main button, a package manager's is unchanged.
  `update.auto_install` defaults to `on_quit` (a stored choice stays, package managers stay
  `off`); a download not finished at quitting never holds quitting up. `update.status` carries
  `install_after_download`.

### Fixed

- **SVG viewer: arcs of a huge radius and intermediate canvases have budgets** (RC-100-78,
  `svg-viewer` 0.1.5): the element pass counts the cubic curves kurbo cuts every arc into, as
  kurbo counts them and as often as usvg builds the shape (paths, circles, ellipses, rounded
  rects, the path of a `textPath`), at most 1,048,576 per picture and 64 per arc of a `d`, since
  svgtypes empties an arc's buffer from the front, quadratic in its curves. Before drawing, the
  canvases resvg 0.49 takes for isolated groups (opacity, filter with its region and a canvas per
  primitive and input, mask, clip path) and for embedded SVGs are summed as resvg computes them,
  at most 64 M pixels, beside the 16 M of the pattern tiles; the walk visits at most four times
  the element budget. Both end in `too_complex` before usvg or resvg does the work.

- **Dialog windows no longer vanish behind others or send rCommander to the background**
  (RC-080-73): a dialog's, a question's or a Lister's window that closes or hides while it has the
  keyboard gives it explicitly (`window::gain_focus`) to the open question, else the modal dialog
  opened last, else the window it was opened from, else the main window - on every system, after
  Windows' release of the locked owner; a window that goes without the keyboard (a job's progress
  while another program is used) moves no focus. On Linux and macOS a focus that lands on the main
  window or a dialog's window under a modal dialog or a question is handed back to it, once per
  500 ms while it has not landed, so a compositor that refuses it cannot start a ping-pong. Under
  X11 the dialog and question windows get `WM_TRANSIENT_FOR` (their owner) and
  `_NET_WM_WINDOW_TYPE_DIALOG` through `x11rb` before they map; Wayland keeps the two focus rules.

## [0.19.0] - 2026-11-05

### Added

- **Viewer plugins by file name, and a Dockerfile viewer** (RC-100-80): a plugin's manifest
  claims whole file names beside extensions (`[match] names`: case-insensitive, `*` the only
  wildcard, the file name only; a manifest with names needs `min_app_version` 0.19.0). An exact
  name is asked before every extension, a name pattern after them, so `Dockerfile` and
  `Dockerfile.dev` open in the new bundled Dockerfile viewer 0.1.0 (instructions, flags,
  variables, directives, continued lines, heredocs, the shell form in the shell viewer's colours)
  while `Dockerfile.toml` stays TOML. The config viewer 0.2.0 takes `.env.*`, systemd units,
  `.gitmodules`, `.npmrc` and `.dockerignore`; the shell script viewer 0.2.0 the start files of
  zsh, bash and ksh, `.envrc`, `PKGBUILD` and `APKBUILD`. `plugins_list`, the install preview and
  an update's added permissions show the names.
- **The JSON viewer reads JSONC, JSON5 and JSON Lines** (RC-100-80, `json-viewer` 0.3.0): by
  the extension, `.jsonc` with `//` and `/* */` comments and a comma before a closing bracket,
  `.json5` with those and its bare keys, single-quoted strings and numbers, `.jsonl` and
  `.ndjson` a value per line, each line checked and coloured for itself and the tree a list of
  the lines' values. Comments get the comment colour, also on the lines inside a `/* */`;
  `pretty` lays out the values without the comments and no longer leaves an empty line after a
  comma before a closing bracket.
- **Three bundled viewers: SQL, Makefiles and server configuration** (RC-100-81), each built as
  the Python viewer is (one streamed pass, a line index within 16 MiB, `highlighted` only,
  nothing granted, the setting `encoding`, locales en, de, fr, es, native unit tests, the 100 MiB
  case `#[ignore]`d). `plugins/sql-viewer/` (`rc-plugin-sql-viewer` 0.1.0) for `.sql`, `.ddl`,
  `.dml`, `.psql`, `.pgsql`, `.mysql`: one keyword table for ANSI, PostgreSQL, MySQL, SQLite and
  T-SQL, types, literals, functions called, strings with `''` and prefixes, quoted names
  (`"..."`, `` `...` ``, `[...]`), variables and parameters, nested block comments and
  PostgreSQL's dollar-quoted bodies over lines; a `.mysql` file or a MySQL/MariaDB dump reads `#`
  comments, `"..."` strings and backslash escapes. `plugins/make-viewer/` (`rc-plugin-make-viewer`
  0.1.0), claimed by `[match] names` (`Makefile`, `makefile`, `GNUmakefile`, `*.mk`;
  `min_app_version = "0.19.0"`) and `.mk`: targets, special targets, every assignment flavour,
  references and function calls (nesting bounded at 32, no recursion), directives, `define`
  bodies, continued lines, tab recipes with the shell viewer's colours as far as they need no
  grammar. `plugins/server-config-viewer/` (`rc-plugin-server-config-viewer` 0.1.0), claimed by
  name (`nginx.conf`, `*.nginx`, `httpd.conf`, `apache2.conf`, `.htaccess`, `ssh_config`,
  `sshd_config`, `crontab`, `hosts`, `*.conf`) and `.nginx`, `.htaccess`: a grammar each for nginx,
  Apache, OpenSSH, crontab and hosts; `*.conf` is a pattern, asked after the config viewer's
  extension claim: the config viewer declines a nginx- or Apache-like `.conf` (RC-100-80) and this
  plugin takes it by its first line that is no comment (a block, a `;` without `=`, a tag, an
  Apache directive), declining an INI-like one.
- **The bundled C-family viewer** (RC-100-82): `plugins/c-family-viewer/`
  (`rc-plugin-c-family-viewer` 0.1.0), one plugin and one lexer for C (`.c`), C++ (`.cpp`, `.cc`,
  `.cxx`, `.hpp`, `.hh`, `.hxx`, `.h`, `.ino`), C# (`.cs`, `.csx`), Java, Kotlin (`.kt`, `.kts`),
  Go and Rust, the language by the extension of the name the host gives (`source-info`), never
  by the content; output `highlighted` only, nothing granted, the setting `encoding` as the
  Python viewer's. Per language a sorted table of keywords, types and constants and the rules
  that differ: the C/C++ preprocessor (`#include <path>`, `#define NAME`, backslash splices of
  directives, `//` comments and strings), C++ raw strings `R"d(...)d"`, C#'s `#region`, verbatim
  `@"..."`, interpolated `$"{x:N2}"` and raw `$$"""..."""` strings, Java/Kotlin annotations and
  text blocks, Kotlin templates `$x`/`${...}`, Go raw strings, Rust lifetimes (a type's part,
  never a character), raw/byte/C strings, attributes, macros `name!` and raw names `r#type`,
  nested comments in Rust and Kotlin. A lexer without backtracking, a streamed line index within
  16 MiB; a sample test per language, a 5 MiB file within the manifest's time limit; locales en,
  de, fr, es.
- **The MCP gate keeps a call log; reading a terminal's screen asks** (RC-080-66): every tool
  call is a row of `mcp_audit_log` (migration 0023, retained 10 000 rows / 30 days) - session,
  tool, class, decision, the answer's code, the arguments masked and cut to 2 KiB, never an
  answer - while `mcp.audit_log` is on (default); Settings > MCP lists it by session and clears
  it, and no MCP tool reads it. `terminal_read_screen` is destructive now and asks, with "allow
  for this session" on that terminal; `mcp.token.rotate_on_start` (default off) gives every
  start a new token; the stdio bridge ends with an error at its first failure; `queue_load`
  refuses a list saved again after its class was judged (`queue_changed`); `files_set_attributes`
  with a group-writable mode asks.
- **Fuzzing of the parsers of outside data and a coverage measurement** (RC-080-72): six
  cargo-fuzz targets in `fuzz/`, a workspace of its own on a pinned nightly (FTP `LIST`/`MLSD`,
  `known_hosts`, tar/zip/7z listings, Total Commander's INI files, the terminal's OSC sequences,
  plugin manifests), run by `scripts/fuzz.sh` (60 s per target, corpus seeded from the test data)
  and 5 min per target by the nightly local run; `scripts/coverage.sh` measures the line and
  function coverage per crate with `cargo llvm-cov nextest`.

### Changed

- **The secret canary sweep drives the riskiest paths too** (RC-080-61): the sweep
  (`rc-mcp/tests/secret_canary/`, split from `secret_canary_sweep.rs`) makes each tool's
  arguments from its input schema and fails on a tool it cannot fill; it runs over the
  Streamable HTTP transport as well, with `mcp.token` a canary of the answers, the HTTP server's
  own refusals, the events and the logs; a last pass redeems the confirmation codes, so
  `ssh_exec`, `terminal_send_input`, `terminal_read_screen` and `workspaces_apply` reach their
  core against the in-process SSH server (counted), never against the machine. Canaries are
  looked for as hex in both cases, base64 from offsets 0/1/2, URL-encoded and UTF-16 LE/BE too,
  each form with its counter-check, and in every value of every table the database has.
- **Semver-compatible updates before 0.19.0**: svgtypes 0.16.2, trash 5.3.0, winnow 1.0.5.
- **CI: `taiki-e/install-action` 2.87.32 -> 2.89.1** (public PR #18, Dependabot), pinned by
  commit in `ci.yml` and `release.yml`; the SHA checked against the upstream tag.

### Fixed

- **Bundled plugins come back after a change of the signing key** (RC-100-79): an installation
  whose bundled viewers were installed under the development key - not a root of a release build
  since 0.18.0 - kept them, unloadable, because `sync_bundled` leaves an installed version alone.
  At the start an installed bundled version refused as `plugin_key_untrusted` or
  `plugin_key_mismatch` is now replaced by the bundled package of the same id and version
  (staged, the old one moved aside, renamed in); its switch, version choice and settings stay. A
  version that verifies, one a person installed, and one withdrawn or changed on disk are left as
  they are; each replacement writes a warning line (id, version, old code). The Plugins page no
  longer calls such a package "unsigned": a plugin none of whose versions verifies shows its
  manifest's name, version and kind (read for display, never run) and the reason ("key not
  trusted", else the refusal's text); `plugins_list` carries the code as `refused`
  (`installed/bundled.rs`, `installed.rs`, `plugin_admin/listing.rs`).
- **A closed terminal's program ends even when it ignores the hang-up** (RC-080-62, Linux and
  macOS): `trap '' HUP`, `nohup` or a daemon kept running, and with it two threads per closed
  terminal. The close now lets the PTY's master go at once; a program still running 2 s after
  the `SIGHUP` gets `SIGTERM`, 2 s later `SIGKILL`, to its process group and the terminal's
  foreground group (`nix`, no own `unsafe`; `local_pty/ending.rs`, `hangup.rs`). A program that
  ends on the hang-up gets neither, a process detached with `setsid` is in neither group; with
  `terminal.end_programs_on_close` off only the program itself is signalled. Windows is
  unchanged (job object).
- **Terminal limits, the clipboard, system programs and WSL shells** (RC-080-65, audit
  2026-11-03): the OSC scanner now gates the parser - an OSC sequence longer than 64 KiB (OSC 52:
  1 MiB of text) is dropped whole before `vte` buffers it; titles lose bidi and control
  characters and keep 256 characters; the local and SSH input queues (1024 writes, a full one
  refuses with `terminal_input_full`) and the terminal's requests to the session are bounded. A
  program's OSC 52 copy reaches the clipboard only from the terminal a panel shows, at most
  1 MiB, with a status line naming the terminal; the new setting `terminal.osc52_remote` (on, as
  in Windows Terminal) lets SSH terminals copy too. `wsl.exe`, `cmd.exe` and Windows PowerShell
  are started by their System32 path only (`SystemRoot` only when absolute, else `C:\Windows`;
  `rc_vfs::system32`), a missing one fails with its path. A WSL distribution's login shell is
  asked once per run; `csh`/`tcsh` get `!` quoted as `\!`. A login script's tap that falls behind
  ends the run with `login_script_output_overflow`; a folder a WSL shell reports is refused when
  its translation has an empty, `.` or `..` name.
- **SSH, SFTP and FTP: revoked host keys, upload rights, the plain-FTP question, keepalive**
  (RC-080-67): a `known_hosts` import keeps its `@revoked` keys (`revoked_host_keys`, migration
  0024) and a server presenting one stops with `host_key_revoked`, before and without any trust
  question; the Host keys page lists them last and removes one after a yes (GuiOnly), MCP lists
  them (`hostkeys_revoked`). An FTPS certificate question shows the certificate of its own
  handshake (a refusal slot per control connection, emptied before each handshake). An SFTP
  upload is created `0600` and gets `sftp.upload_rights` (644) once complete. A plain FTP login
  with a password asks before `USER`/`PASS` (`ftp.ask_plaintext`, on: once or until rCommander
  closes). The FTP keepalive asks every idle connection at once, 10 s each.
- **File operations and VFS: the rest of the 2026-11-03 audit** (RC-080-70): a file downloaded or
  unpacked keeps at most 0775 of its mode and nothing the process's umask
  takes away (0775 under umask 022 is 0755; `rc_vfs::umask`, read once). A copy within one FTP
  server holds the turn to open its two streams only while it opens them and per server, so a
  paused one no longer stops every other such copy. A device call after a timeout waits for the
  one still running instead of running beside it. A pack without "overwrite" never replaces an
  archive that took the name while it ran (`rename_no_replace`). A `.rcpart` that is a link is
  started over, never continued, and appending opens with `O_NOFOLLOW` on Unix. On macOS the
  multi-rename's name keys are NFC and case-folded (`FsRules::MACOS`), so `\u{c4}` and
  `A\u{308}` collide in the preview. A long listing still arriving merges each batch into the
  sorted rest instead of sorting all of it per flush; the archive pipe reuses its chunks and
  unpack-to-temp copies through 256 KiB.
- **Links to folders are copied and moved** (RC-080-63): F5 and F6 of a symbolic link or a
  junction to a folder ended in `not_copyable`. As Total Commander's `CopyLinks` and
  `IgnoreLinks`, the new setting `ops.copy_links` decides: `contents` (the default) copies the
  folder it leads to as a plain folder, and a move to another file system then removes only the
  link, once everything below it arrived; `link` makes the link anew at the target with its
  target unchanged (`links_unsupported` where the target makes none); `skip` passes it over and
  counts it as skipped. A move within one file system renames the link itself, whatever the
  setting says. A link that leads back into its own path is not followed (`link_loop`), so a copy
  never runs without end (`rc-ops` `links.rs`, `copy_dirs.rs`).
- **A failed multi-rename leaves nothing under a hidden name** (RC-080-64): a run that fails in
  the middle of a swap or a ring left an entry under its temporary name `.rc-rename-*`, hidden on
  Unix. Such a run is now reversed by its own job (setting `rename.undo_on_failure`, on), and the
  dialog says so with the first error; off, or when the reversal fails too, the dialog lists each
  parked entry with the name it was to get, the job's report (`rename_stopped`, also in
  `ops_list`) carries the list and the error log the same. Each step now renames with
  `rename_no_replace`, so a name taken in the moment before the rename is never overwritten.
- **Vault and database: export password, KDF caps, file permissions, restore** (RC-080-68, the
  low vault findings of the 2026-11-03 audit): an export with passwords and keys needs an export
  password of eight characters (`exchange_password_short`); a sealed export asking argon2 for
  more than 256 MiB, 8 passes or 4 lanes is refused before anything is derived
  (`exchange_kdf_too_costly`, `KdfParams::IMPORT_MAX`; the own database keeps 1 GiB); parameters
  below the release floor are refused on read in a debug build too - only a process that makes
  keys as weak itself, the tests, reads them (`open_export` takes the reader's own parameters).
  On Unix the database, its `-wal`, `-shm` and `-journal` are `0600` from their creation and
  tightened at every start. A restore refuses a backup with a table, index, trigger or view its
  migrations do not create, or with their trigger changed (`restore_foreign_object`); the copy
  is written through its owner-only handle instead of `fs::copy`, which gave it the source's
  permissions; the digest is read through the handle of the file that is renamed, which must
  still have its name, before and after the swap.
- **Update and plugin hardening from the audit of 2026-11-03** (RC-080-69): the update plan
  itself refuses a program outside the program folder (`Plan::validate`, not only the journal's
  check); a roll-back puts the database copy back only once no window and no headless
  `rcommander mcp` holds the new `update/database.lock` (10 s), else the program files roll back
  alone and the start shows `update.instance_running`; a plugin key confirmed at install is
  stored only after the package verified in full, compile included; host HTTP time is credited
  back to a plugin call at most per request's limit and 60 s per call (`plugin_http_time_budget`);
  the SVG viewer blanks the DOCTYPE so no entity expands, counts the nesting on the parsed tree
  too and stops the parse at its node budget (SVG viewer plugin 0.1.4); `lru`'s unsound
  advisory under iced is documented (`docs/security/dependencies.md`).
- **A slow shell extension no longer freezes the window; panics and poisoned locks reach the
  error log** (RC-080-71): the Explorer context menu invokes its entries with
  `CMIC_MASK_ASYNCOK`, as the Explorer does, so a handler may finish on a thread of its own.
  Every place that awaits a task or joins a thread logs a task that died of a panic as `error`
  (target `panic`, the task's name, the place); every lock a panic poisoned is taken through the
  crate's `recover.rs` (`lock_or_recover`, `read_or_recover`, `write_or_recover`), which writes
  one `warn` with the lock's name, clears the poison and goes on with the state as before - 126
  call sites, no silent `PoisonError::into_inner` left (`repo_lints/poison.rs`).
- **The Total Commander import keeps `%` as Total Commander does** (RC-080-71): a `%variable%`
  that is not set stays as written instead of the entry being skipped (`unknown_variable`), one
  set to nothing becomes nothing, the names after it are still replaced, and a `%` that opens no
  name (`C:\100% done`) is text. Only the variables Total Commander puts into paths are read
  (RC-080-35); any other name stays as written, so no secret reaches the report. `\\?\` before a
  drive or a share is dropped (`\\?\C:\x` is `C:\x`), a volume path keeps it.

## [0.18.1] - 2026-11-04

### Fixed

- **Dragging files starts the system's drag at once** (RC-080-01, Windows): local entries go to
  the shell's drag loop (`SHDoDragDrop`) as soon as the pointer passes the drag threshold, not
  only when it leaves the window - the drag image and the copy and move cursors show from the
  start, and Alt+Tab in the middle of a drag drops into the window switched to, as in Total
  Commander. A drop back on the other panel still opens the copy dialog (F5; with Shift the move
  dialog), on the panel it came from nothing (`app/drag/own.rs`). Over rCommander's own window
  the cursor shows copy (winit's drop target). Remote entries keep the drag inside the window and
  start their drag-out also when the window loses the focus. The release that ends such a drag is
  no click: it moves no cursor and clears no marks (`mouse.click_clears_marks`); the drag tests
  drop through the system's path where the system runs the drag (Windows CI).

- **After an update the notice links the changelog** (RC-100-06): "Updated to X" offered *What's
  new*, which opened the Updates page with nothing new on it, and *Later*, which meant nothing
  there. *What's new* now opens the changelog in the browser (the About page's address) and puts
  the notice away; the other action is *Close*. An offer and a failed update keep the Updates
  page and *Later*. The setting's help says so.

### Changed

- **komac 2.17.2 and winget manifests on schema 1.28.0** (RC-100-53): the release workflow's
  winget job pins komac 2.17.2 (winget-types 0.6.0, checksum pinned), which writes every
  manifest with `ManifestVersion: 1.28.0` and the 1.28.0 `$schema` headers - checked by letting
  2.17.2 and 2.16.0 each write a package's manifests (2.16.0: 1.12.0 throughout).
  `packaging/winget/*.yaml.in` move to 1.28.0 with it, so komac rewrites nothing and the three
  files agree.

## [0.18.0] - 2026-11-04

### Added

- **MCP: ask before reading or writing outside the panels' folders** (security audit H2, public
  PR #17): the protected setting `mcp.ask.outside_panels` (off) turns every read or write tool
  call whose path argument leads outside both panels' folders into a question, as a destructive
  tool asks - judged where the path really leads (`..`, links and junctions followed; a path not
  there yet by its nearest existing folder; inside an archive, the archive file). Only this
  machine's disks are judged. The deny lists stay as the second line. MCP: no new tool; the
  setting is `mcp.*` and so never an agent's.

### Changed

- **Semver-compatible updates before 0.18.0**: async-lock 3.5.0, ctutils 0.4.8, russh 0.65.1,
  toml 1.2.0, toml_edit 0.25.18, toml_writer 1.2.0, zip 9.3.0; async-executor 1.14.1 (1.14.0
  was yanked). `deny.toml` loses the ignores of zip's and zstd's advisories, which match nothing
  any more.
- **Release CI signs the bundled plugins in a step that compiles nothing** (audit M9, public PR
  #11): `scripts/build-plugins.sh --build-only` builds without the key, `--sign-only` packages
  and signs; no build script or proc macro of a dependency runs while the key is there.

### Fixed

- **MCP boundary hardened** (audit H2, M1, M2, M3, M11, public PR #6): a changed connection
  (`connections.update`, `connections.save`, a config import; a theme change aside) takes back
  every `ssh_exec` grant bound to it; `files_set_attributes` takes at most mode 777 and never
  o+w (no set-uid, set-gid, sticky or everyone-writable bit); `workspaces.on_start` is refused to
  an agent (`setting_protected`), the window still sets it. The read guard knows the tokens of
  npm, PyPI, Cargo, gh, Vault, Terraform and rclone, shell and client histories, the browsers'
  password stores and the gcloud, Azure, keyring and `pass` folders; the mask knows npm's
  `_authToken` and tokens by their prefix (`ghp_`, `github_pat_`, `glpat-`, `npm_`, `xox?-`,
  `hvs.`, `AKIA`, from 20 characters). The write guard adds `.bash_aliases`, the X session
  files, fish's `conf.d` and `functions`, Git's configuration, Cargo's, `.vscode/settings.json`,
  `~/.local/bin`, desktop launchers, `environment.d` and Plasma's `env`.
- **Sparse tar bombs stopped** (audit H1, public PR #7): a GNU sparse entry's stored blocks are
  its packed size, so the ratio limit sees a few KB declaring a terabyte of holes.
- **Archive entries held together against the archive's size** (audit M10, public PR #14): zip,
  tar and 7z entries whose stated packed sizes add up to more than the archive (overlapping zip
  entries), or small entries whose sum passes the compression ratio, stop the listing with
  `archive_limit`.
- **Update and plugin trust** (audit M8, M16, public PR #8): a stored update offer not newer than
  the running version is neither downloaded nor installed (`update.no_offer`); the update client
  never falls back to a default client without https-only, redirect rule and timeouts; the
  development plugin key `rcommander-dev-v1` is a root only with debug assertions or the feature
  `rc-plugin-host/dev-plugin-key`, never in a release build.
- **File operations** (audit M6, M7, M14, public PR #9): a file from a server, a device or an
  archive keeps no set-uid, set-gid or sticky bit and nothing everyone may write (mask 775);
  a recursive Change attributes sets no mode or read-only flag through a link below the start,
  and a link's own time instead of its target's; listing a local folder on Windows no longer
  follows a link onto a share (no sign-in with the Windows account by merely listing).
- **SSH terminal start folder** (audit M5, public PR #10): typed as `cd -- '<folder>'`, and a
  folder holding `&`, `|`, `<`, `>`, `^` or `%` - which cmd on a Windows OpenSSH server would run
  or expand - is not typed at all.
- **Panics into the error log** (audit M20, public PR #12): a panic hook writes message, place
  and thread as one masked `error` line (target and code `panic`) before the previous hook runs;
  a window on Windows has no stderr.
- **Import warns of a moved connection with indirect secrets** (audit M15, public PR #13): the
  `endpoint_with_secrets` warning also counts a shared credential, a secret source and a login
  script's `send_secret`, not only the connection's own secrets.
- **A move's copy is durable before its source goes** (audit M17, public PR #15): `Vfs::sync`
  (local: `fsync` of the file and, on Unix, its folder; Windows `FlushFileBuffers`, a read-only
  copy left to the lazy writer) runs before a cross-volume move removes the source; a failed
  sync keeps the source.
- **Shell-integration marks carry a session nonce** (audit M4, public PR #16): a shell started
  with the app's integration gets `RC_SHELL_NONCE` (local environment, `WSLENV`, cmd's `PROMPT`)
  and its snippets end every OSC 133, 7 and 9;9 mark in `;rc=<nonce>`; such a session ignores
  marks without it, so a mark in a program's output types no `cd` and moves no panel. A snippet
  added by hand, without the app's environment, works as before.
- **winget manifests back on schema 1.12.0**: komac 2.16.0 (winget-types 0.4.3) knows no newer
  schema, rewrote every `$schema` header and the installer's `ManifestVersion` to 1.12.0 and left
  the other two files at 1.28.0, so winget-pkgs refused the 0.17.0 pull request
  (`InconsistentMultiFileManifestFieldValue`). `packaging/winget/*.yaml.in` return to 1.12.0
  until a komac release writes 1.28.0.

## [0.17.0] - 2026-11-02

### Added

- **Phones, tablets and cameras as drives** (RC-100-61): a device on USB over MTP shows in the
  drive bar under its own name with a phone symbol, in a group "Devices", and appears or goes
  without a restart. Its storages are its top folders; files are read, copied and moved both ways
  through the queue, deleted, and folders created - what the device says it cannot do is refused
  before it is asked. A locked phone, or one not set to "File transfer", says so
  (`device_unavailable`) instead of showing an empty folder. Windows through WPD (`rc-vfs`
  `device`, `BackendId::Device`, a file written onto the device spooled to a temporary file and
  sent whole), Linux through gvfs (`gio mount`, the mount folder on the local backend); macOS
  lists none. Setting `drives.portable_devices` (on). MCP: `drives_list` lists the devices,
  `panel_change_drive` opens one; no new command.

### Changed

- **aes 0.9.4**: the semver-compatible update before 0.17.0 (`cargo update`, transitive through
  zip's `aes-crypto`).
- **rc-ops integration tests in one binary** (RC-080-49): the 31 test files in
  `crates/rc-ops/tests/` are modules of one test binary, `tests/ops/` (`main.rs`, `support`
  declared once); `memory_profile.rs` stays its own binary, since it measures the peak memory
  of the whole process. A run links two rc-ops test binaries instead of 32; a test's name is
  now `<module>::<test>` in `--test ops`.
- **winget manifests on schema 1.28.0**: `packaging/winget/*.yaml.in` move from `ManifestVersion`
  1.12.0 to 1.28.0 (schema header and field); the rendered manifests validate against the
  published 1.28.0 JSON schemas.
- **russh 0.65 and alacritty_terminal 0.26** (RC-100-58): `russh` 0.63.3 to 0.65.0 in `rc-remote`
  and `rc-term` - the client API rCommander uses is unchanged (host-key check, password, key,
  agent, keyboard-interactive); an agent that fails to sign now leaves the login free for the
  next key or method instead of stalling it. Only the in-process test server follows the new
  `auth_publickey*` signatures. `alacritty_terminal` 0.25.1 to 0.26.0 (`ChildExit` carries an
  `ExitStatus`, which neither `rc-term` nor `rc-term-widget` reads); `signal-hook` 0.4 comes with it.
- **sevenz-rust2 0.24 and lzma-rust2 0.25** (RC-100-59): `sevenz-rust2` 0.23.0 to 0.24.2 (it
  rejects many malformed headers and blocks with an error instead of a panic or an abort, and
  writes the empty-file bit vectors whole), `lzma-rust2` 0.21.0 to 0.25.0 (tar.xz; `XzReader`
  rejects unaligned stream padding and retries an interrupted read between streams). The 7z reader in `rc-vfs` keeps the archive whole, since
  `BlockDecoder` now walks the folders and empty files inside a solid block itself; the
  decoder-memory, size, ratio and path checks are unchanged. `sevenz-rust2` brings its own
  `lzma-rust2` 0.23, a second copy until it moves to 0.25.
- **base64 0.23, resvg 0.49, roxmltree 0.21** (RC-100-60): the direct dependencies move, no
  call changes for base64. The RDM import names every
  roxmltree parsing option (no DTD, the node limit, no entity resolver). The SVG viewer plugin
  0.1.2: its `<use>` budget follows `href` before `xlink:href`, as usvg 0.49 now does, and
  matches the namespace itself, since roxmltree 0.21's `attribute()` matches local names. An SVG
  inside a `data:` URL still draws no image of its own, which usvg 0.49 would otherwise allow.
  rustybuzz leaves the tree, and with it the RUSTSEC-2026-0206 exception. pulldown-cmark stays
  at 0.12, iced's version: the preview finds raw HTML with the parser iced renders with.

### Fixed

- **SVG viewer: the `<use>` budget counts what usvg builds** (RC-100-76): three gaps let a
  small file make the renderer build billions of elements. An SVG embedded as a `data:` picture
  now takes its expanded elements from what the document left, each time usvg reads it. An id
  defined twice counts at its first element, as usvg maps it, and a reference is read as
  `svgtypes` reads it, with spaces around `#id`. SVG viewer plugin 0.1.3.
- **SVG viewer: markers and patterns count against the budget** (RC-100-77): usvg draws a
  marker's content at every vertex of a shape (arcs cut into many curves) and copies a pattern's
  content for every shape painted with it, so nested markers or patterns multiplied a few
  kilobytes into billions of elements. The budget counts both as usvg instantiates them -
  attributes, style sheets and `style` attributes, inherited and through `<use>` - and refuses a
  ring of markers or patterns. The canvases resvg draws pattern tiles into are limited to 16 Mi
  pixels per picture together.
- **Live SFTP suites open the vault at its release floor**: `scripts/live-tests.sh sftp` builds
  with the `release-test` profile, where the vault refuses KDF parameters below `KdfParams::MIN`;
  the suites asked for 64 KiB, so every live test failed with `Vault(BadParameters)` before it
  reached the server. Found verifying RC-100-58; 26 live tests pass again.
- **winget: superseded pull requests are closed again** (RC-100-53): `scripts/winget-supersede.sh`
  looked for komac's former title `New version: ...`; komac now writes `Add version: ...`, so no
  older pull request was found or closed, without a warning. Both titles are taken.
- **`scripts/tests/sign-update.sh` with a built `rc-pack`** (RC-100-04): the test signed with a
  throw-away key, which `rc-pack` refuses since the build embeds the real update root; it failed
  whenever `target/` held an `rc-pack`. The stand-in now drives the script's runs, and a real
  `rc-pack` checks that a key other than the root stops the run without a manifest.

## [0.16.1] - 2026-11-02

### Fixed

- **zip 9 against RUSTSEC-2026-0429** (RC-100-59, part): `zip` 8.6.0 to 9.2.2 - `ZipArchive::extract`
  aborted the process on a symlink entry with a large declared size. rCommander called it only on
  an update archive already checked against the signed manifest. `rc-vfs` reads the UTF-8 flag
  through the general purpose flags, `rc-plugin-host` takes member names as `Result`.
  `sevenz-rust2` and `lzma-rust2` stay with RC-100-59.

## [0.16.0] - 2026-11-02

### Added

- **The bundled Python viewer** (RC-100-74): `plugins/python-viewer/` (`rc-plugin-python-viewer`
  0.1.0) for `.py`, `.pyw` and `.pyi`, and by the magic `#!` a script whose first line names
  `python` (`probe` declines any other shebang), built as the PowerShell viewer is (one streamed
  pass, a line index within 16 MiB), output `highlighted` only, nothing granted. Keywords, the
  soft keywords `match`, `case` and `type` where they head a statement; decorators, the name after
  `def` and built-in functions as `function`; the name after `class` or `type`, built-in types and
  exceptions as `type-name`; `True False None` as `literal`; numbers with `_`, `0x`/`0o`/`0b`,
  exponents and `j`; comments, operators; strings with every prefix (`r u b f t` and their pairs,
  any case), triple quotes over lines, and f-/t-string fields coloured as code with strings in the
  same quote, nested f-strings, `{{ }}`, `!r` and format specs, as Python 3.12 reads them. A
  string its line ends unclosed, or a triple-quoted one the file leaves open, is `invalid`. The
  setting `encoding` as the PowerShell viewer's; locales en, de, fr, es; native unit tests, the
  100 MiB case `#[ignore]`d.

### Changed

- **Dependencies current before the release**: `cc` 1.11.0, `crc32fast` 1.5.4, `unicode-script`
  0.5.9 (semver-compatible; the majors stay with RC-100-58 to RC-100-60).
- **Plugin toolchain on Wasmtime 50** (RC-100-57): `wasmtime` 49.0.5 to 50.0.1 (with Cranelift
  0.137), `wit-component`/`wit-parser` 0.258.3 to 0.261.0, `wat` to the 1.261 line Wasmtime 50
  brings, `wit-bindgen` 0.62 to 0.63 for the bundled plugins and both SDK templates, in one step.
  The WIT contract `rcommander:plugin@0.3.0` is unchanged; compiled plugins move to the compile
  cache's `wasmtime-50.0.1` folder, and the next prune drops Wasmtime 49's entries.
- **The drive setting names any drive letter** (RC-100-73): the name and help of
  `drives.follow_on_own_drive` and the help of `drives.follow_other_panel` say "a drive letter in
  the command line (such as d:)" instead of "d:", in English, German, French and Spanish; text
  only, the keys and the behaviour stay.
- **A plugin's calls kept short** (RC-100-75): Settings > Plugins shows a plugin's calls as one
  summary line - how many, how many failed with the newest failure's code, the mean duration,
  computed by SQL over the retained `plugin_executions` (`Db::plugin_execution_summary`) - above
  its latest calls, which open on a click (a stop of the focus ring) and are closed by default.
  New protected setting `plugins.recent_calls_shown` (10, 0-100; 0 leaves the list out, the
  summary stays): `plugins.list` and MCP `plugins_list` answer with at most that many calls
  (before: always 50), plus `summary` and `calls_shown`.

### Fixed

- **Switching workspaces no longer piles up tabs** (RC-100-72): `workspaces.capture` keeps a tab's
  lock, and the old default `replace_keep_locked` kept locked tabs, so one workspace's locked tabs
  stayed when the next was called up and opened again on the way back. The default of
  `workspaces.apply_mode` is now `replace_all` (each panel shows exactly the workspace's tabs;
  `replace_keep_locked` and `add` stay selectable), and in every mode a folder the panel shows
  already is not opened a second time, so calling workspaces up in turn keeps the tab count.
- **A middle click on the taskbar button opens another window** (RC-100-67): on Windows a middle
  click or Shift+click on rCommander's taskbar button, and the program's entry in its jump list,
  started nothing (0.15.0). The main window and every dialog window now carry an AppUserModelID
  per installation, the quoted executable as relaunch command and the name rCommander
  (`platform/taskbar.rs`, `platform/windows/taskbar.rs`), the dialogs in the main window's
  group. A start whose window does not open writes its reason into the error log instead of
  ending without a trace.

## [0.15.0] - 2026-11-01

### Added

- **Workspaces: engine, database and MCP** (RC-100-68): what both panels show - each panel's
  tabs with folder, sort, view and lock, the file list or a terminal (local, WSL, SSH), the active
  panel, the divider, a theme per mode - saved under a name (migration `0022_workspaces.sql`) and
  called up at once with `workspaces.apply`: by `workspaces.apply_mode` the tabs replace the
  panel's and locked ones stay (or replace all, or are added), a running terminal of the same kind
  is reused, a deleted or unreachable server is left out with a note; the applied workspace is
  active and its theme draws ahead of the window's. `workspaces.capture` saves the panels as they
  are; `workspaces.on_start` names the workspace the window applies at the start. Ctrl+Shift+W
  (`workspaces.manager`), a key per workspace (`workspace:<id>`), MCP tools `workspaces_*`.
- **Workspaces window, palette rows, menu and keys** (RC-100-68, the window's half): Ctrl+Shift+W
  opens the workspaces window (`app/workspaces/`, `DialogWindow::Workspaces`, a card while
  `appearance.dialog_windows` is off): the list with a filter (Enter or a double click applies
  and closes, Insert makes one of the panels as they are, F2 renames, Delete or F8 deletes after a
  question, Ctrl+Up and Ctrl+Down move it, the active one marked) and the form of the one at the
  cursor (name, own key, theme of each mode, active panel, split, per panel the tabs with place,
  path, the panel's folder, order, lock, the active tab, files or a terminal with its kind and
  start folder); Take current state, Apply, Save, Close. Each workspace is a palette row
  "Workspace: <name>" and an entry of the new Workspaces menu (with "Save current state as..."
  and "Manage..."), both rebuilt on `WorkspacesChanged`, the Win32 menu too; the Shortcuts tab has
  "Add key for a workspace...". The active workspace's theme comes before the window's theme of
  its mode; what an apply left out goes to the status bar; `workspaces.on_start` is applied once
  the window runs, and the form's "Call up when rCommander starts" sets it to the workspace at
  the cursor or empties it.

- **Panels read again on return to the window** (RC-100-69): coming back to rCommander from
  another program reads each panel with a file list on a local drive or WSL share again
  (`panel.refresh`: cursor, selection and scroll stay); a switch between rCommander's own windows
  (focus back within 300 ms, `app/refocus.rs`) reads nothing. Settings on the page Folders:
  `panels.refresh_on_focus` (on) and `panels.refresh_on_focus_network` (off) for network drives
  and shares; servers, archives, terminals, flat views and running listings are left alone.

- **Screenshot of a WSL distribution's theme** (RC-100-56): a screenshot scene may name `{wsl}`,
  the default (else the first) installed WSL distribution as the engine lists it; where there is
  none the scene is skipped and named in the run's manifest, never faked. The new scene
  `wsl-theme` shows a panel on the distribution in Solarized dark beside a local one in the
  window's Fluent dark.
- **Eight more built-in colour themes** (RC-100-65): Gruvbox, Dracula (its light mode Alucard),
  Catppuccin (Latte and Mocha), Tokyo Night (its light mode Tokyo Night Light), Everforest,
  Rosé Pine, Kanagawa and Ayu, each light and dark with its own terminal colours and at WCAG AA
  contrast; 28 built-in themes in all. The palettes are MIT-licensed and credited in `NOTICE`.

### Changed

- **Connection tree editing and folder stars** (RC-100-63): a toolbar above the connection
  manager's tree and a context menu (right click, Shift+F10, the context-menu key) rename, move
  up and down, outdent and indent, star and delete, the menu also makes a connection, a folder
  or a copy; keys Ctrl+Up/Down, Ctrl+Left/Right, Space on a folder. `sort_order` of
  `connections.move` and `folders.move` is now the position among the siblings of the same kind,
  the level numbered densely in one transaction (`rc-db` `connections/order.rs`). Dragging shows
  an insertion line (upper third before, lower third after, the middle of a folder into it,
  below the last row the end of the root). Folders get the drive-bar star: `Favourites` gains
  `folders_shown`/`folders_hidden` (the root level on by default, old JSON reads), new command
  `connections.set_folder_favourite` (MCP `connections_set_folder_favourite`), `drives.list`
  gives each server `folder_buttons` and lists them in the tree's order (folders first),
  `connections.list` names `bar_folders`; a starred subfolder is a drive-bar button of its own
  that opens its `Folder` pulldown. Supersedes decision 24eb801 (only top-level folders). Icons
  Indent, Outdent and Star in the icon font.
- **About links open in the browser** (RC-100-64): a click on a published address on the About
  page opens it in the default browser (only `http`, `https`, `mailto`, as the Markdown preview's
  links); a copy button beside it copies it, and when the system refuses to open it the address
  is copied and a note says so.
- **Menu bar in the theme's colours on Windows** (RC-100-66): Windows draws the menu bar as Linux
  does, in the theme's colours (`drawn::active` replaces the constant `DRAWN`). The setting
  `appearance.menu_bar_style` (`drawn` | `native`, Appearance > Theme and window, Windows only)
  brings the Win32 menu back; a switch takes the muda menu off or attaches it without a restart,
  keeping the client size. Alt with a letter goes to the drawn bar; Alt alone opens no system
  menu (the subclass stops `SC_KEYMENU` but for Alt+Space).
- **Dependencies**: `zstd` 0.13.4 and `zstd-safe` 7.4.0 (semver-compatible, before the 0.15.0
  release).
- **Rust 1.99.1**: `rust-toolchain.toml` pins the 1.99.1 point release (stable since
  2026-10-13) instead of 1.99.0; `rust-version` stays 1.99.

### Fixed

- **Window classes on Linux** (RC-100-70): the main window carries the Wayland `app_id` and
  X11 `WM_CLASS` `rcommander`, every dialog window `rcommander-popup`, so Hyprland, Sway and i3
  can float the dialogs with one rule. The menu entry names `StartupWMClass=rcommander`; the deb
  and rpm add a hidden `rcommander-popup.desktop` that gives the dialogs the app's icon.
- **Linux: one interface font** (RC-100-71): the generic sans-serif and monospace families are
  set at the start to the system's (`fc-match`, else the first installed of Noto Sans, DejaVu
  Sans, Liberation Sans, Cantarell, Ubuntu, or Noto Sans Mono, DejaVu Sans Mono, Liberation Mono)
  instead of cosmic-text's Open Sans and Noto Sans Mono; where those were missing, a dialog's
  semibold title drew in another family than its buttons. Windows and macOS unchanged.
- **Drive bar pulldowns under their button** (RC-100-62): the drive menu opens right under the
  button clicked - a bar button, `»`, a folder's button or the drive line's drive - kept inside
  the window, instead of at a fixed height over the panel; Alt+F1/Alt+F2 keep the old place.
  `»` lists exactly the items the bar cut off, in its order (a folder as a heading over its
  servers), a folder's button only its servers (subfolders indented); the network drive actions
  stay in the full menu. A drive's context menu opens under its button too.

## [0.14.0] - 2026-11-01

### Added

- **Theme per WSL distribution** (RC-100-56): `appearance.wsl_themes` gives each WSL distribution
  a light and a dark theme (`Distro<TAB>light<TAB>dark` per line, checked for known themes of the
  right mode). A panel on `\\wsl.localhost\<distro>` or `\\wsl$\<distro>`, its tab and a WSL
  terminal of the distribution draw with it, and open terminals recolour on a change; the Themes
  tab has a section "WSL distributions" on Windows. `appearance.connection_themes` switches the
  distributions' themes too; an import leaves out a theme the target has not, with a hint.
- **A colour theme from the command palette and by a key** (RC-100-55): the palette has a row per
  theme and mode, "Theme (dark): Nord", made from the themes the window knows each time it opens,
  the chosen ones marked; the Shortcuts tab's "Add key for a theme..." records a key that runs
  `theme.select { mode, id }`, a row of its own (`theme:<mode>:<id>` in `keys.overrides`, so it
  travels with the settings export) changed, removed and reset like any other; a key whose theme
  was deleted stays, is marked and answers `theme_unknown`. `reach.json` has a kind `listed` for
  palette rows from a list. A screenshot step opens the settings on a page and tab
  (`"page": "appearance", "tab": "themes"`), and the scene `settings-themes` shows the Themes tab
  with an own demo theme.

### Fixed

- **Release notes in the update offer** (RC-100-05): `scripts/release-publish.sh` passes the
  version's section of `RELEASE-NOTES.md` to `rc-pack update manifest build`, so the manifest
  `release.yml` publishes carries notes and the Updates page shows what a new version brings;
  until now only manifests signed locally with `scripts/sign-update.sh` had them.
- **Homebrew channel test on Linux** (RC-100-52): the local tap of `package-channels.yml` holds
  only the kind under test, so `brew test` no longer resolves the formula's name to the cask and
  refuses it from an untrusted tap.
- **Empty dialog windows on Wayland** (RC-080-23): the file operations' dialog windows (copy,
  move, new folder, ...) were hidden for their next opening, which winit ignores on Wayland, so
  the closed dialog's window stayed on screen without content (Hyprland, GNOME). Under Wayland
  (`WAYLAND_DISPLAY` or `WAYLAND_SOCKET` set) they are closed instead
  (`platform::dialog_window::hides`); Windows, macOS and X11 keep reusing them.

### Changed

- **Dependencies** (semver-compatible, `cargo update`, Dependabot #3): among them tokio 1.54.1,
  rmcp 3.8.0, aws-lc-rs 1.19.0, suppaftp 12.2.1, muda 0.21.2, uuid 1.29.0 and the icu 2.4
  crates; `cargo deny check` passes. suppaftp 12.2's `resume_transfer` only arms the offset for
  its own data commands, so `rc-remote` now sends `REST` itself (`ftp::connection::rest`) and a
  resumed FTP download still starts at its offset.

## [0.13.0] - 2026-10-31

### Added

- **Package managers** (RC-100-52): a Homebrew tap with a cask for macOS and a formula for Linux
  (`degoya/homebrew-rcommander`) and a Scoop bucket (`degoya/scoop-rcommander`), rendered from
  `packaging/` by `scripts/package-managers.sh` (`--check` against the last release) and pushed by
  release.yml after each release. `rc_update::install_kind` knows `scoop`, `homebrew`, `winget`,
  `deb` and `rpm` (`RCOMMANDER_INSTALL_KIND`, the path, the `install-kind` marker,
  `VERSION.txt`): such an installation never replaces itself, reads the stable channel, has the
  automatic install off, and the Updates page shows the manager's command with "Copy command";
  `update.status` carries `install_command`. The hidden `rcommander install-kind` prints the kind
  for the channels' CI (`package-channels.yml`).
- **winget** (RC-100-53): `degoya.rCommander` as the portable zip, a pull request to
  `microsoft/winget-pkgs` per release (komac, `WINGET_TOKEN`), the older open one closed
  (`scripts/winget-supersede.sh`).
- **deb and rpm, a signed apt and dnf repository** (RC-100-54): `scripts/package-deb-rpm.sh`
  (`scripts/package-linux.sh --deb --rpm`) with nfpm, a desktop entry and hicolor icons; the
  packages on every GitHub release; `scripts/package-repo.sh` and `release.yml`'s `apt-dnf` job
  file them into `degoya/rcommander-packages`, signed with the key `rcommander-packages`, the
  newest three versions kept; `packages-repo.yml` installs and upgrades with apt and dnf.
- **Colour themes** (RC-100-50): a theme sets every colour of the window and the terminal's
  palette; one per light and dark mode (`appearance.theme_light`, `appearance.theme_dark`).
  Built in: Fluent (default), Mac (macOS), Classic, High contrast, Solarized and Nord, each light
  and dark with terminal colours. Own themes (table `themes`, migration 0020) are made, duplicated,
  renamed, deleted and edited on the Appearance page's tab *Themes* (formerly *Colours*), with a
  live preview Cancel takes back, and exported and imported as `.rctheme` files checked at the
  boundary; they go with the settings export. The list colours of RC-100-43 become a "Custom"
  theme at the first start. Commands `theme.list`, `theme.select` (MCP `theme_list`,
  `theme_select`) and the window's `theme.save`, `theme.delete`; open terminals take a new
  palette without a restart.
- **A theme per connection** (RC-100-51): a connection chooses a theme for the light and one
  for the dark mode (connection manager, Theme (light) and Theme (dark), Default the window's;
  `connections.theme_light`, `theme_dark`, migration 0021). Its panel - list, headers, status line,
  tab - and its SSH terminal draw with it, an open terminal recoloured without a new session;
  the window, dialogs, the other panel and local and WSL terminals stay global; a deleted theme
  falls back. Switch `appearance.connection_themes` (on). `connections.create`, `.update`, `.save`
  and their MCP tools take and check `theme_light`, `theme_dark` (`theme_unknown`,
  `theme_wrong_mode`); a theme-only change keeps the session; duplicate and the connections export
  carry them, an import without the theme says `theme_missing`.

### Fixed

- `scripts/public-ci.sh` no longer reads a timeout or network failure of `gh auth status` as
  "not signed in" (exit 2): it tries three times and then ends with exit 1, not finished; only
  gh's own not-signed-in or invalid-token answer is exit 2 (RC-100-31).

## [0.12.0] - 2026-10-30

### Changed

- **A Mac look on macOS**: the menus sit in the system's menu bar (muda's `NSMenu`, with the
  application menu - About, Settings on Cmd+, , Services, Hide, Quit - and the Window menu) instead
  of the bar rCommander draws (`DRAWN` is now Linux only); entries carry no key equivalent, so the
  keymap's keys and the text fields' Cmd+C still reach the window. Cmd acts as the keymap's Ctrl
  (Cmd+R refreshes, Cmd+Shift+P opens the palette; Ctrl still works) and keys show as the Mac
  writes them (Cmd+Shift+F as ⇧⌘F). The colours are macOS's greys for light and dark mode with the
  accent chosen in System Settings (`AppleAccentColor`), the interface font is San Francisco and
  the monospace font Menlo. The main window's title bar is transparent over the content, with the
  traffic lights on the window's own surface (Finder's look); the content keeps their height free.
  Two settings, both on, switch it (RC-100-49): `appearance.macos_look` (at the next start) gives
  macOS the look of the other systems - WinUI's colours with the default accent, the default fonts
  and the system's title bar - while the menus stay in the system's menu bar;
  `keys.macos_cmd_as_ctrl` (at once) leaves Cmd to the system, so only Ctrl is the keymap's Ctrl
  and keys show with the Control symbol (⌃⇧F). Contributed by dogsventuring-sascha (PR #2).

### Fixed

- **wasmtime 49.0.5**: the plugin host's Wasmtime is raised from 49.0.4 to 49.0.5 in
  `Cargo.lock` (cranelift 0.136.5), which fixes RUSTSEC-2026-0422 (typed functions with `i31` or
  `nullref` arguments may panic), RUSTSEC-2026-0423 (cross-engine type confusion with host-created
  struct types) and RUSTSEC-2026-0424 (unchecked memory use when borrowed resources move between
  components); `cargo deny` on GitHub refused the old version.

## [0.11.1] - 2026-10-30

### Fixed

- **An SFTP server that folds case is treated as one**: when the backend opens it `stat`s the
  home directory as named and with one name in the other case, both at once (one round trip,
  nothing written); the same object means the server folds case, as OpenSSH on NTFS or APFS
  does, and an error or a home without a letter keeps it case-sensitive. Copying `Data` into
  `data/sub` is refused there and a rename that only changes the case goes through a temporary
  name; the setting `sftp.case_sensitivity` (`auto`, `sensitive`, `insensitive`) overrides the
  probe. The SFTP conformance test runs its case check again on every disk, and the test server
  can fold case (RC-080-60).

## [0.11.0] - 2026-10-30

### Added

- **Selecting and copying in the Markdown preview** (RC-020-14): the mouse selects across
  paragraphs, headings, list items, table cells and code lines; Shift+click extends, a double
  click takes a word, a triple click a line; Ctrl+A selects all and Ctrl+C copies the selection
  as plain text, one line a block. iced's `rich_text` is drawn unchanged inside a `Selectable`
  wrapper (`viewer/selectable.rs`) that hit-tests a paragraph of its own; the blocks' text is
  collected with the parse by the same `markdown::view_with` pass (`viewer/select.rs`). The new
  setting `viewer.markdown_select` (on) turns it off.

## [0.10.0] - 2026-10-30

### Added

- **The interface in German, French and Spanish** (RC-100-47): `locales/de.json`, `fr.json` and
  `es.json` are compiled in beside English, a key a catalogue lacks reads in English. The new
  setting `appearance.language` (Appearance > Window; Automatic, English, Deutsch, Français,
  Español - each name in its own language) picks one; Automatic takes the system's language when
  rCommander has it, else English. It takes effect at the next start and is a schema row, so
  `settings.get`/`settings.set` reach it over MCP. The repo lint `catalogues` holds every
  catalogue to `en.json`'s keys and placeholders, without an empty text.

### Changed

- **The terminal keys sit on the physical key** (RC-100-48): the keymap can name a key of the
  main block by where it sits, `Ctrl+[Semicolon]` (the W3C code in brackets; `keymap/physical.rs`).
  The terminal toggle, the new terminal and the maximize are bound this way, so they are Ctrl+Ö /
  Ctrl+Ä on a German keyboard, Ctrl+; / Ctrl+' on a US one and Ctrl+Ñ / Ctrl+´ (a dead key) on a
  Spanish one, also after a layout switch. The toggle and the new terminal also sit on the key
  left of 1, `Ctrl+[Backquote]`: Ctrl+` on US, Ctrl+^ (a dead key) on German, Ctrl+² on French
  AZERTY, where Ctrl+M stays Multi-Rename (owner 2026-10-29). Menus, palette, context menus, the drive
  bar and the Shortcuts tab show the active layout's character (Windows: `MapVirtualKey` through
  winsafe, the menu bar again after a switch; elsewhere the US character). Keys in character form
  keep working and win over a key by place; the Shortcuts tab records a punctuation mark, an
  umlaut or a dead key by place. The keyboard reference prints such a key as `Ctrl+Ö / Ctrl+;`.

## [0.9.1] - 2026-10-29

### Fixed

- The release workflow found no package to publish: the three upload patterns share `artifacts/` as their root, so each package arrived in a subfolder; the publish job now gathers them into one folder first. v0.9.0 was tagged but never published (RC-100-32).
- The screenshot run's Lister scene waited for a Lister window of its own, which the run never opens; it now captures the Lister over the main window (RC-100-45).

### Changed

- The public repository and the wiki no longer carry the roadmap: `ROADMAP.md` joins `docs/` in `scripts/public-exclude.txt` and the README points at the changelog only (owner 2026-10-29).

## [0.9.0] - 2026-10-29

### Added

- **Public export to GitHub, repository and wiki** (RC-100-30, after rDownloader):
  `scripts/export-public.sh X.Y.Z` turns `git archive` of a release tag, without
  `scripts/public-exclude.txt` (`docs/`, `AGENTS.md`, `CLAUDE.md`, `.claude/`, the maintainer's
  workflow scripts), into one fresh commit "Release X.Y.Z" with tag `vX.Y.Z` in a local clone of
  `github.com/degoya/rCommander`; `scripts/export-wiki.sh X.Y.Z` does the same for the wiki,
  leaving out `<!-- private page -->` pages and `<!-- private -->` sections. Both refuse a link
  into what is left out, a private name outside `scripts/public-names-allow.txt` and anything
  gitleaks finds; nothing is pushed without `--push`. `CONTRIBUTING.md`, `SECURITY.md`,
  `CODE_OF_CONDUCT.md`, issue and pull-request templates and `dependabot.yml` for strangers; the
  README points to GitHub Releases, the wiki and rcommander.net. Help > About links the GitHub
  repository, wiki and changelog. The MCP coverage page is `crates/rc-mcp/mcp-coverage.md`, the
  dialog keys `crates/rc-engine/keymap/contexts.md`, the logo `crates/rcommander/resources/brand/`,
  the wiki page for plugin authors `develop/plugin-development.md`.

- **GitHub CI and release workflows, macOS packages** (RC-100-31, RC-100-44): `ci.yml` runs the
  preflight (shellcheck and gitleaks at their pins, cargo-deny online), clippy `-D warnings` and
  nextest on Linux x64 and arm64, Windows (MSVC) and macOS (Apple Silicon, Intel), the plugins'
  wasm32 lint and unsigned build, and packs `rCommander.app` for both Mac architectures;
  `workflow_dispatch` narrows the runner images (`platforms`). `release.yml` on `v*.*.*` signs
  the plugins once (`RCOMMANDER_PLUGIN_SIGNING_KEY`), packs all five targets, writes SHA256SUMS
  with a Sigstore bundle and the signed update manifests (`RCOMMANDER_UPDATE_SIGNING_KEY`) and
  publishes the release with the version's `RELEASE-NOTES.md` section.
  `scripts/public-ci.sh <branch> [--platforms ...]` exports a branch as `ci/...`, runs `ci.yml`
  there, waits, records the green per tree (`.git/rc-verified-ci`) and deletes the branch on
  green; `scripts/ci-log.sh <run>` prints a run's failures. A wave's integration branch runs it
  on Windows before the merge.
  `scripts/package-macos.sh` builds `rcommander-<v>-macos-<arch>.zip` (Info.plist from
  Cargo.toml, bundle id `net.rcommander.app`, icon, plugins in `Resources/`, ad hoc signature);
  the package scripts take `--plugins <dir>`, Windows packs natively under Git Bash, Linux arm64
  natively on arm64. On macOS the bundled plugins are read from the app's `Resources/plugins`,
  Delete moves to the Trash (`NSFileManager`) and the boot volume's link in `/Volumes` is no
  drive of its own.

- **A release pipeline with evidence, as rDownloader cuts its releases** (RC-100-32):
  `scripts/release-pipeline.sh X.Y.Z [--push] [--resume] [--plan]`, started detached by
  `scripts/release-start.sh`, runs preflight, the version bump, `check.sh --full`, the Windows and
  Linux (x64, arm64) packages as checks, their verification, the documents gate, the job archive,
  the release commit, the merge into `main`, the public CI, the tag, the push and the public
  export, wiki and website; every step's output, exit and size go into
  `artifacts/release-evidence-X.Y.Z.log` with the run's nonce, and `scripts/tag-release.sh`
  refuses a tag unless every earlier step of this run passed on the tree it tags. A beta
  (`X.Y.Z-beta.N`) stays off `main`. For the public repository's `release.yml`:
  `scripts/release-assets.sh sums <dir>` and `scripts/release-publish.sh update-manifest <dir>
  <tag>` (`rc-pack`, key from `RCOMMANDER_UPDATE_SIGNING_KEY`, a warning without it); the
  `release` skill.

- **Screenshots of the real window, taken on Windows** (RC-100-45): the hidden flag
  `rcommander --screenshots <scenes.json> --out <dir> [--demo-root <dir>]` starts the window on
  a throwaway profile (its own database under the temporary folder), a demo tree with a tar
  archive and four `example.com` connections without a secret - no MCP server, nothing
  restored, nothing connected - runs each scene's steps (keys through the keymap, read and write
  commands, the settings opened, a Lister closed, an MCP question shown), saves
  `iced::window::screenshot` as `<dir>/<scene>.png`, writes `screenshots.json` and removes the
  profile and the demo tree. The scene file is read strictly: an unknown field or parameter, a
  deleting, executing or trust command, a name that could leave `<dir>` or a limit passed ends
  the run before the window opens. `scripts/screenshots.sh [--release] [--deliver]` runs it
  through `run-windows.sh` with `scripts/screenshots/scenes.json` (eleven scenes, alt texts in
  `alts.json`), fetches the pictures to `artifacts/screenshots/<version>/` and with `--deliver`
  copies them to the website's `public/screenshots/` and the wiki's `images/screenshots/`.

- **`scripts/update-website.sh X.Y.Z [--push]` brings rcommander.net to a release** (RC-100-46),
  as rDownloader does it: it sets the website's `app/data/release.json` (version, release date
  kept on a re-run) and `site.json`'s version, checks the site's wiki links against the public
  wiki, runs the site's tests, generates it, checks the download page links the version's
  GitHub release assets and commits `Release X.Y.Z` in the website repository; a pre-release is
  refused, `--push` pushes the site's branch, nothing is deployed. Test
  `scripts/tests/update-website.sh`. The website itself (separate repository) now names
  `https://rcommander.net` and `degoya/rCommander`, offers the Windows, Linux and macOS archives
  with `SHA256SUMS`, shows the screenshot scenes of RC-100-45 and describes the viewer plugins.

- **Signed update manifest per channel** (RC-100-04): the new crate `rc-update` with the Ed25519
  envelope under `rcommander.update-manifest.v1`, the compiled-in root `rcommander-update-v1`
  (a placeholder that fails closed until the owner's key is in), the manifest checks in
  rDownloader's order, the `rc-pack` binary (`keygen`, `update manifest build|verify|bump`) and
  `scripts/sign-update.sh` with its script test; copied and adapted from rDownloader at 26c8592a6.

- **Update check, notice and verified download** (RC-100-05): background checks of the GitHub
  releases (stable, beta) or a mirror, the floors stored first, offers never below the running
  version, `update.status` and `update.check` for MCP, the status bar notice, the settings page
  Updates with the release notes, the download checked by size and SHA-256; all `update.*`
  settings protected.

- **Install, restart and roll back** (RC-100-06): `update.install` (window only) copies the
  database first, hands a journal to the hidden `rcommander apply-update`, switches the portable
  program files through `.previous/` and the trash, waits for the new version's proof and takes
  everything back otherwise; a start recovers an interrupted update before the database opens.

- **Automatic updates and the clean-up after them** (RC-100-07): `update.auto_install` off,
  `on_quit` or `when_idle` (no input, job, terminal, SSH session or dialog for
  `update.idle_minutes`), never again by itself for a version that failed; after a proven update
  only the newest database copy stays, for `update.backup_retention_days`.

### Fixed

- **rCommander ends whole when it closes** (RC-080-58): the exit is bounded - the MCP server
  gets 2 s (its graceful shutdown gives up open requests after 1.5 s), the app's runtime 1 s
  for its blocking tasks, then the process ends with `std::process::exit`; a guard thread armed
  as iced ends finishes and ends the process when iced's own runtime waits on a blocking task
  for more than 1 s. A process without a window no longer keeps the terminals' job objects, the
  shells and the locked exe. A step Windows refuses for a terminal's job object is a `warn` with
  the step and the OS error, never the command line; each exit phase writes a `debug` line.
- **A drive whose root lies below a drive letter is a drive of its own on Windows**: the drive of
  a folder is the longest drive root above it, then its letter or share, so the folder per drive
  and the other panel's folder go by that drive as on Linux (RC-080-59).
- **Total Commander's `wincmd.ini` from the root of a drive is found**: a registry path such as
  `\totalcmd\wincmd.ini` without an install folder is kept on the current drive instead of being
  dropped (RC-080-59).
- **Reading a folder as a file on Windows is "is a directory"**: the local backend turns
  Windows' "access denied" for a directory opened as a file into `is_a_directory`, as on Linux,
  so reading a folder fails by its kind, not as a missing permission (RC-080-59).

## [0.8.7] - 2026-10-29

### Changed

- **The viewer's backward search over FTP opens a data connection per span, not per MiB**
  (RC-080-57): on a backend that starts a read at an offset but cannot seek (FTP's `REST`) it
  reads a span before the offset forwards on one stream and keeps the last match, the span
  doubling from two chunks up to 32 MiB (`MAX_SPAN_CHUNKS`); memory stays one chunk and the
  overlap. Local files, SFTP and archive entries search as before. `scripts/perf.sh --cases`
  unpacks each format in a process of its own (`perf archive-pack`, `perf archive-unpack`), so
  an unpacking's peak memory holds nothing of the packing.

## [0.8.6] - 2026-10-29

### Changed

- **Database, MCP gate and repo lints tightened** (RC-080-54, code audit 2026-10-28): migration
  0019 adds plain indexes on `connection_folders(parent_id)`, `connections(folder_id)`,
  `connections(login_script_id)` and `credentials(folder_id)`, so a folder's members, a
  folder's delete cascade and a deleted script's trigger no longer scan; the MCP gate reads the
  policy, the headless-code switch and the exec-grant minutes in one query, the retention limits
  come from one `LIKE 'retention.%'` query, and a device or NT path is refused without listing
  the drives; the rekey shares its statement text per column; the instance file is read up to
  4 KiB; the server's instructions live in `rc-mcp/src/instructions.md`, held against the tools
  by a test; the test-only confirmation APIs left the build. The repo lints count focus stops per
  kind (pick lists, togglers, sliders, pressed `mouse_area`s; marker
  `// focus-ring: pointer only`), judge each spawn by its own chain, ignore comments, count no
  test file's key as used, fail on an unreadable file and skip only the workspace's `target`;
  arm64 Linux joins the licence list and cargo-deny's graph.
- **`scripts/perf.sh` makes its test folders on disk** (RC-080-54): `RC_PERF_DIR` defaults to
  `${XDG_CACHE_HOME:-~/.cache}/rcommander-perf` instead of the log directory under `/tmp`, which
  as a tmpfs ran out of space at 1 000 000 files.
- **The endpoint check of a connection with secrets runs inside the save's transaction**
  (RC-080-54 for RC-080-50): `Db::update_connection_with` and `Db::save_connection_with` take an
  `EndpointRule`; under `KeepWhileSecretsHeld` the change's own `BEGIN IMMEDIATE` refuses a new
  host, port, kind or user of a connection that holds a secret (`endpoint_change_needs_gui`);
  `connections.update` and `connections.save` use it for every MCP call, so a secret stored by
  another process between the look and the write stops the move too. A client's cancel of an MCP
  call reaches the engine command.

### Fixed

- **An MCP call confirmed without the window runs what was confirmed** (RC-080-55): a headless
  confirmation code is issued for the call frozen to the panel - its answer names the arguments
  with the selection or the cursor's entry written out - and redeeming it runs exactly that call
  with its panels pinned, whatever is selected by then; a call allowed for the session freezes
  and runs pinned too. A panel in another folder by then ends the call with `panel_changed`.
- **The engine's smaller findings of the code audit** (RC-080-50, code audit 2026-10-28): the
  dead commands `secrets.set`, `secrets.clear`, `panel.open_archive` and `terminal.resize` are
  gone (the form saves through `connections.save`, Ctrl+PageDown is `panel.open_entry`, a panel
  sizes its terminal itself); a copy, move or delete opens the backend of every source, so a
  local file and one at `sftp://` go in one call; comparisons by content stop with the token of
  their call (`Engine::dispatch_cancellable`, `dispatch_mcp_cancellable`); `file.open` shows a
  folder below a name that is no UTF-8; an MCP endpoint check and its write run under the
  secret writes, so no secret stored between them goes to the new server; a grant that ran out
  is announced when it goes, and one grant is kept once; `files.search` keeps its walk for the
  next page (5 minutes, at most 8 searches) instead of walking from the start for every page;
  small files are compared from one read; `settings.get` reads every row in one query; the
  hotlist order, an MCP question's context and the sync walk (both sides listed at once) cost
  less; the read guard of an MCP copy judges its paths in batches on one blocking task.
- **Remote and terminal, the smaller findings of the code audit** (RC-080-51, code audit
  2026-10-28): an SSH session once used for SFTP closes after its idle time again - the kept
  SFTP backend is dropped when unused for that long; a kept FTP session is no longer kept from
  a login that started before the connection changed, and the loser of two logins at once says
  `QUIT`; `sftp://<name>` of two quick connections with one name means the newest; a quick
  connection saved as a connection is removed again when its secret cannot be stored; its user
  may hold no control character; restoring the tabs waits for a folder at most as long as the
  drive bar waits for a drive (2 s), so a share that does not answer no longer holds the start;
  a file opened from an archive is unpacked under a folder of the user's own (Unix:
  `rcommander/unpacked` in the runtime or cache folder at 0700) with a name made by `tempfile`;
  a terminal's program goes into its job object by its process handle, not its id, and each
  start carries `terminal.end_programs_on_close` itself (`LocalCommand`); a paste with a control
  character but a tab (Ctrl+C, Ctrl+U, Ctrl+W, a backspace, an escape) asks first, as one with a
  line break does; a shortcut's COM calls run on a thread of their own; an OpenSSH private key
  is parsed once.
- **Smaller audit findings in rc-ops, rc-checksum and the plugins** (RC-080-52, code audit
  2026-10-28): combine refuses listed part sizes that overflow (`io`) instead of wrapping; a
  local move's rename no longer replaces a file that took the free name after the conflict
  check (`already_exists`); a pack finds the archive it replaces in its disk's case, so the old
  `Archive.zip` never lands inside `archive.zip`; a file that grew while it was packed goes in
  with its counted size, is a `verify_failed` failure, and "move to archive" keeps it; a rename
  job's steps are held below their directory when submitted; tar.zst writes whole buffers into
  its pipe, the archive pipe reads into one buffer, the UTF-8 decoder puts together only the
  character a window cut; a secret source's http answer and a refused secret are wiped, and its
  refused port is decided once when the grant is made; `ChecksumError::io` names write failures.
- **A move on one disk never replaces what took the free name** (RC-080-56): the rename onto a
  free name refuses an existing target in the one call (`Vfs::rename_no_replace`; Linux
  `renameat2(RENAME_NOREPLACE)`, Windows `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING`, a
  look first where the file system has neither); a file that appeared since the conflict check
  is asked about again, a folder is merged into, and "rename the existing target" never moves it
  onto a numbered name taken meanwhile.
- **The rest of the code audit in the window** (RC-080-53, code audit 2026-10-28): a plugin is
  installed only from the file its preview read - the preview reports the package's SHA-256,
  `plugins.install` takes it (`digest`) and refuses a file swapped since with
  `plugin_package_changed`; the colour dialog is owned by rCommander's window rather than the one
  in front; a panel that moved while the window missed events drops the old folder's message;
  the ssh_config import asks the vault for whichever key met a lock and drops the hosts of a
  failed preview; the Lister drops a picture asked for before a reload; Quick Connect refuses
  port 0; the Total Commander and RDM imports name a connection's kind as the form does; the
  progress title says Packing and Unpacking; blank lines of the colour rules are no rule on the
  tab either. Per frame: the colour rule editor, the SSH command output (read-only editors built
  once), the login script's prompt check, the pick lists (no copied options, the font lists
  built once), the connection tree (borrowed rows, one lowercasing pass for a filter), the
  Lister's last page (kept per layout) and the status line's numbers on a selection change (by
  the names that changed) no longer cost a pass or a copy each. The font database is locked
  only to find a face, and a colour look is reused instead of leaked anew. The focus-ring lint's
  new findings: the plugin version and the multi-rename preset lists are pick stops, the rest
  pointer-only rows and layers, marked.

## [0.8.5] - 2026-10-28

### Changed

- **FTP links looked up when used, a setting for the old way, the measurements of the cases**
  (RC-080-46): an FTP listing shows its links at once instead of asking the server about up to
  64 of them first; entering, opening, viewing or copying a link looks it up, and a link to a
  folder shows as one from then on in that session. The new setting
  `ftp.resolve_links_in_listing` (Transfers page, off) looks them up in every listing, after the
  transfer, as before. `scripts/perf.sh --cases` measures unpacking 10 000 small files from a
  solid 7z and a `tar.xz` and the viewer on a large file over the in-process FTP server.

## [0.8.4] - 2026-10-28

### Changed

- **One copy of each helper in the window** (RC-080-48, GUI half, code audit 2026-10-28): the
  vault question and its command (`app/vault_ask.rs`) for the connection manager, the database
  dialog's exchange and Quick Connect; one import page state for the ssh_config, Total Commander
  and Remote Desktop Manager imports; one question queue and trust view for the host-key and
  certificate dialogs (`app/trust.rs`); one list window for find files, synchronize dirs, the
  diff and multi-rename (`app/list_window.rs`); `Chord::is_plain` for the ~40 inline modifier
  checks; `settings::stored_bool` for the switches; one task stores a recent-entries list; one
  conflict preset for the copy and the unpack dialog; `rc_ops::Meter` measures the window's
  operations too. Behaviour unchanged, but the synchronize-dirs rows now keep their view full
  on a resize, as the other lists do.
- **Copies from the audit merged, backend half** (RC-080-48, code audit 2026-10-28): one Total
  Commander mask tokenizer (`rc_ops::mask::split_line`) for the selection, unpack, search and
  synchronize masks - `;` and white space separate everywhere, double quotes keep a mask
  together, a trailing `\` marks a directory mask, also in the search's include masks; one wire
  path, child join, home and tree helper for FTP and SFTP (`rc-remote`'s `wire` and `tree`),
  removing a remote tree now stops at 256 levels; one location helper for `ftp://` and
  `sftp://`; in `rc-ops` one pump-and-land step for copy and resume, one cancel race
  (`Control::or_cancel`) and every temporary name scheme in `rc_ops::temp_name`
  (`is_temp_name` knows them all); one key derivation on the blocking pool in `rc-vault`; the
  registry's groups listed once (`command_groups!`, which `scripts/mcp-coverage.sh` reads); each
  engine error code written once; the MCP tools' `confirmation` argument from one schema
  transform instead of 31 unread fields.
- **Unpacking, the viewer over FTP and the terminal without quadratic costs** (RC-080-46, code
  audit 2026-10-28): an archive keeps a reading session between reads - the reader and the
  format's index on a producer thread that walks a solid 7z block or a tar stream on - and
  unpacking reads the files in the archive's order, so a solid 7z or a `tar.*` unpacks in one
  pass and a zip's central directory is read once; a cancel stops the producer also while it
  still unpacks towards its entry. The limits (decoder memory, entries, streams) and the
  `.rcpart` staging hold as before. The viewer starts a read on FTP at its offset (`REST`), and
  a backward search over a backend that only streams reads the file once forwards. The terminal
  copies what a frame shows under the lock and draws without it, centres a wide glyph over its
  two cells, keeps combining marks with their glyph and shapes a lone ASCII glyph the basic
  way; the engine looks for shells and starts a terminal on the blocking pool. An FTP listing
  reaches the panel in batches as it arrives, its links last.

## [0.8.3] - 2026-10-28

### Added

- **Acceptance status, test list from the jobs, a small local CI** (RC-080-49, code audit
  2026-10-28): the status qualifier `Partial (Abnahme offen ...)` for a job with only acceptance
  boxes open - `scripts/archive-jobs.sh --check` refuses it where other boxes are open,
  `--acceptance` lists the candidates, `scripts/session-state.sh` counts them apart.
  `scripts/testlist.sh` makes the Windows test list from the jobs' open acceptance boxes and
  `--apply` ticks them back into the job files. A pre-push hook (`check.sh --preflight`) and a
  nightly systemd user timer (`scripts/nightly.sh`: `check.sh --full` in nextest's `ci`
  profile), installed only by `scripts/install-hooks.sh`. `check.sh` lints the plugins' guest
  code for wasm32 and, in the Windows lane, the libraries without `--all-targets`; a green
  `--full` on a clean tree stamps HEAD and `scripts/worktree.sh finish` warns without that
  stamp (`RC_FINISH_REQUIRE_GREEN=1` refuses). `RC_LOCK_HELD` carries the holder's PID and
  counts only from an ancestor holding the lock; script tests for the lock, `jobs.sh`,
  `worktree.sh` and the installer. `release-test` keeps line tables (the Windows test package
  carries `rcommander.pdb`); the sccache size and `target/` upkeep are in
  `docs/development.md`.

### Changed

- **Large selections and large batches without quadratic costs** (RC-080-45, code audit
  2026-10-28): a panel's selection is one copy-on-write set (`rc_engine::Selection`) that a
  command's answer, a cursor step and the window's copy of the state share; a refresh, a toggle
  and Ctrl+Shift+B look names up through one index of the entries instead of one search per
  name; `Engine::panel_path` reads a panel's folder alone. A batch of N jobs reads both panels
  again once, when its last job is over, and its jobs are measured once per operation. A
  progress event patches the job's row in the bar and the queue window
  (`rc_ops::Queue::job_progress`), and the queue window builds only the rows around its scroll
  offset. A cursor step or a selection change rebuilds no tab row; the file icons are asked for
  only when the rows on screen change. In `rc-ops` a transfer finds a subtree by the index range
  of its walk, the stream pair's buffers are made once per job, and the progress goes into the
  job's snapshot when it is published, not per buffer.

### Fixed

- **Bounded import parsers and engine bookkeeping** (RC-080-47, code audit 2026-10-28): the
  ssh_config import reads each file once (before, `Include f f f` nested eight deep read `f` about
  10^8 times), names at most 256 includes and takes at most 1024 hosts and as many pattern names,
  each host with at most 100 key paths and 64 ignored keywords; aliases are found through a map, and
  a line that can change no host any more is not applied again
  (`import/ssh_config/{include,options}.rs`, warnings `include_repeated`, `too_many_includes`,
  `too_many_hosts`). Total Commander's INI reader finds sections and keys through a map. One reader
  of "a regular file of at most N bytes" (`import/bounded_read.rs`) serves the ssh_config, INI, RDM
  and settings-export imports and the plugin packages; a package path naming a pipe no longer blocks
  a thread. Every connection write caps a name, host and user name at 255 characters
  (`text_too_long`) and a key path and start directory at 4096 (`path_too_long`), in `rc-db`'s
  validation. The drive list is not asked again while a list question hangs, its late answer is
  announced; unused SSH session slots leave the pool; the plugin execution records wait in a bounded
  queue (1024); a secret seen again moves to the back of the fingerprint list.
- **One name rule, the plugin key kept, the shell from System32** (RC-080-43, code audit
  2026-10-28): every name rCommander creates from untrusted input keeps one rule,
  `rc_rename::check_plain` - rc-ops' typed names, copies to Windows and unpacked entries, and now
  rc-checksum's combined file (also a `.crc` file's `filename=`), split parts and checksum files,
  which refused only separators and colons; a checksum run checks every listed entry before it
  joins it; a multi-rename name may not turn the reading direction (`rename_name_direction`).
  One list of invisible and direction characters (`rc_rename::invisible`) and one table of key
  markers (`rc_remote::key_markers`). A package for an installed plugin signed by another key is
  `KeyStatus::Changed` and refused (`plugin_key_changed`) before its key is trusted; the person
  removes the old plugin first. `limits.max_concurrent` is enforced: that many calls of a plugin
  run at once, one beyond waits. `cmd.exe` and Windows PowerShell come from
  `%SystemRoot%\System32` before `PATH`, and only absolute `PATH` entries count. The SSH login
  offers the connection's own key first and at most `ssh.agent_max_keys` agent keys (default 5).
- **Dialog races, background work and silent errors in the window** (RC-080-44, code audit
  2026-10-28): an archive's password question no longer replaces an open archive dialog or
  another job's prompt - it waits in its job, and the prompt opens for the oldest waiting job
  once the dialog closed (`archive_ops/password.rs`); F5, F6 and F8 fix the selection when their
  dialog opens; a new sync dialog stops the comparison of the one it replaces; closing the Lister
  stops its search, Enter while one runs keeps the bar; saving the settings restarts the MCP
  server also when a later change fails, Escape while saving leaves the server's state and the
  failure to the window (`settings/saving.rs`), a plugin's typed settings stay until stored; a
  closed network drive dialog's late answer leaves the next one alone; a Lister match inside a
  character marks that character; a stored window size is at most 16000 pixels; a search date
  ending at the epoch is invalid instead of an overflow; the context menu opens in its row's
  column of the brief view; a touchpad's small steps add up to rows (`theme::wheel`). Swallowed
  failures at start-up, of the drive layout, the drag folder, the picture decoder, the MCP
  policy and token, and five engine commands are logged.

- **MCP classes and guards in the engine, open limits closed** (RC-080-42, code audit
  2026-10-28): the class a call really has comes from its typed parameters in the engine
  (`Command::effective_class`, the `ESCALATIONS` table; `Engine::effective_class` adds a lowered
  retention limit and a saved queue list that overwrites) instead of six functions on raw JSON in
  `rc-mcp`; `CommandClass` has no derived order any more but an explicit `stricter()`, and the
  coverage page shows the stricter class. A write-guarded tool runs with both panels pinned
  (`Engine::pin_mcp_panels`): guard and command resolve against the same folders, and `ops_copy`
  and `ops_move` judge `sftp://` and `ftp://` targets where the job writes. A checksum run's read
  guard judges on the blocking pool. `queue_load` passes every place through the write guard, an
  entry with a sensitive source is not loaded and a database error names its entry. A terminal
  has at most 1000 rows and columns, a session at most 16 open confirmation questions (all at
  most 256), argon2id parameters below 19 MiB and two passes are refused in a release build. The
  instance file goes through `rc_db::write_private_file`, the data folder is owner-only on Unix,
  and a search walks the backend of its start folders. Owner's decisions: the write guard also
  refuses `.git/hooks`, `.gitconfig`, `fish/config.fish`, `.bash_logout`,
  `.config/systemd/user` and `.vscode/tasks.json`; the mask finds `key = value`, `key: value`,
  `"key": "value"` and names like `DB_PASSWORD`; `db_backup` keeps the newest `backup.keep`
  (1-1000, default 10) automatic backups and never removes a named one. A job an MCP call
  submits or loads is judged by the read guard again while it runs, each file right before it
  is opened - copies, moves and their resumption, packing, unpacking, the archive test,
  checksums, also after a restart: a file that became sensitive fails as `sensitive_path`
  (`rc-ops/src/read_guard.rs`, `JobOptions::read_guarded`).

## [0.8.2] - 2026-10-28

### Changed

- **The check chain without silent greens** (RC-080-41, code audit 2026-10-28):
  `scripts/check.sh --preflight` also runs `cargo deny --offline check`, the migration pins,
  `set-version.sh --check` and `licenses.sh --offline --check`; a missing shellcheck, gitleaks or
  cargo-deny, or a shellcheck other than the pinned one, fails `--full` (a visible skip under
  `--preflight`); the secret scan fails when its copy of the tree does; the tests run with
  `--no-fail-fast`. The package scripts check the version first and stop when a package of the
  same version from another commit or a dirty tree exists (`RC_REPACK=1`; `scripts/lib/package.sh`,
  test `scripts/tests/package.sh`); the live runs build `--locked`. The Bash guard counts clippy,
  `cargo xwin` and `live-tests.sh`/`perf.sh`/`soak.sh` as runs and `awk`/`sed`/`wc` as filters,
  lets `--version` and `nextest list` pass and names the eight self-locking scripts; the
  migration-number hook reads the edited path's repository.

### Fixed

- **An FTP connection stays in step after a cancelled call** (RC-080-40): a listing, command or
  transfer dropped half-way (a cancelled folder load, a stream dropped while it waited for
  `226`) gave its connection back with the server's reply unread, and the next command read that
  reply as its own. A lease is now marked as owed a reply before every command's wait and while a
  transfer is open, and closes its connection when dropped so (`ftp/pool.rs`, `Lease::pending`;
  the plain commands moved to `ftp/pool/commands.rs`). The home from `PWD` takes the rules of an
  SFTP home: a path with `.`, `..` or `\` gives `/` (`home_of`, `sftp::path::from_wire`), and
  a `PWD` that timed out or failed no longer leaves the first connection in the pool.

- **Import pages, secret-source search and Quick Connect's master password** (RC-080-39): the
  ssh_config, Total Commander and Remote Desktop Manager imports keep the paths their preview was
  read from and import from those; a changed path drops the preview, and a late preview answer is
  left out (`connections/preview.rs`). A secret source's search takes only the answer of its last
  search in its own source. Quick Connect asks for a new master password twice. The export and
  import dialog carries typed passwords only as `SecretString`.

- **`..` takes nothing, drops follow the divider, one fetch job** (RC-080-38): with the cursor on
  `..` and nothing selected, packing, unpacking, the checksum dialogs and multi-rename no longer
  work on the first entry (the engine's cursor) - they do nothing, as in Total Commander; one
  helper `Pane::chosen_names` (selection in listing order, else the cursor's entry, none on `..`)
  serves them, the context menu, the drag and Ctrl+C. A file dropped from the Explorer lands on
  its side of the panel divider (`resize.left_share`), not of the window's middle, and always in
  a maximized panel. A second fetch of remote entries while the session's temporary folder is
  being made asks for no second folder, so the fetch is copied once; a folder made besides is
  removed. Drop and fetch dedup and look-ups are linear. The archive password field is a
  `SecretString` from the first key (`app/drag/fetch.rs` now holds the fetch's `impl App`).

- **No silent loss when unpacking, copying out of an archive, moving or renaming** (RC-080-37,
  code audit 2026-10-28): a file out of an archive - unpacked or copied - goes through
  `<name>.rcpart` onto a disk or a server like every other copy, so a damaged entry or a cancel
  leaves the file it would overwrite as it was (staged, but neither resumed nor kept across a
  restart: `staging::is_staged` and `is_resumable` apart). A move whose source stream ends early
  fails the file and keeps the source (`verify.rs`); a restored move removes the sources of files
  it finds complete at their targets; a case-only rename whose undo fails reports
  `rename_undo_failed` with the temporary name, and a retry goes on from there; "rename" in a
  conflict tries at most 10,000 numbered names and stops on a cancel; a part file or unfinished
  archive that cannot be removed is logged with its path.

- **xz and 7z headers can no longer take gigabytes; the Total Commander import resolves only TC's
  variables** (RC-080-35): an xz block or a 7z coder whose dictionary passes the new setting
  `archive.decoder_memory_mib` (Settings, Folders; 16-4096, 256 by default) is refused as
  `archive_decoder_memory` before anything is reserved - sevenz-rust2 has no limit, so a 7z's
  coders are read from its header first (`rc-vfs/src/archive/sevenz_memory.rs`); a `%name%` in
  `wincmd.ini` outside TC's own list (`COMMANDER_PATH`, `APPDATA`, ...) is skipped as
  `unknown_variable` instead of copying an environment secret into the report
  (`import/total_commander_path.rs`).

- **An MCP question shows exactly what the allowed call runs** (RC-080-34): an exec or destructive
  call an argument of which the mask would change (`password=$(curl ...)`, a cookie or
  authorization header, a bearer token, credentials in an address) is refused with
  `invalid_params` before anyone is asked, and a value is measured unmasked; a call that takes
  the selection, the cursor's entry or a panel's folder is frozen before the question - the panel
  and the names written into its arguments, the panels it reads pinned - so selecting or moving
  the cursor while the question waits changes nothing, and a panel in another folder by then
  ends the call with the new code `panel_changed` (`rc-mcp/src/freeze.rs`,
  `rc-engine/src/mcp_pins.rs`).

### Security

- **Dependencies with security advisories updated** (RC-080-36, code audit 2026-10-28):
  rustls-webpki 0.103.16 (RUSTSEC-2026-0382, certificate verification of FTPS), crypto-bigint
  0.7.10 and ctutils 0.4.6 (constant-time fixes under russh), clipboard-win 5.4.3 (yanked);
  `cargo deny --offline check` is green. zstd 0.13 stays under wasmtime's compile cache (no
  wasmtime release on zstd 0.14), ignored in `deny.toml` with its reason, as is the unmaintained
  rustybuzz of the SVG viewer plugin.

## [0.8.1] - 2026-10-27

### Added

- **Terminal and Connect from the connection manager's tree** (RC-050-15, owner 2026-10-27):
  Shift+Enter opens a terminal on the SSH server at the cursor, Ctrl+Enter connects to it, in the
  tree and in the filter, without walking to the buttons under the form (`connections/keys.rs`,
  `connections/remote.rs`).

### Fixed

- **No see-through line under the dark menu bar on Windows 11** (RC-080-18, owner 2026-10-27):
  the one-pixel line muda paints between the bar and the panels at `WM_NCPAINT`/`WM_NCACTIVATE`
  went onto the window with alpha 0, so the window behind showed through. The menu bar's subclass
  now paints it over opaque in the bar's colour (`platform/windows/menu_bar.rs`, `opaque_line`).

## [0.8.0] - 2026-10-26

### Added

- **`d:` in the command line follows the other panel on the panel's own drive too** (RC-010-29),
  on the owner's wish: with both panels on `D:`, `d:` opens the other panel's folder, as in Total
  Commander; the drive bar and the drive menu still leave a panel on its own drive where it is.
  `Engine::change_drive_to(panel, drive, typed)`, `cmdline.run` passes `typed`. New setting
  `drives.follow_on_own_drive` (Folders, on; it needs `drives.follow_other_panel` on; off: as in
  0.7.0).
- **The connection manager starts in its list, and duplicates a connection** (RC-050-15), on the
  owner's wish: Ctrl+F puts the keyboard in the tree on the connection used last - the row the
  cursor was on when the manager closed in this run, else the one the window logged in to last
  (`connections.last_used`, written by `Engine::login_connection` for the window's calls, never
  for MCP; `ConnectionTree::last_used` in `connections.list`), else the first row - with its
  folders opened; a character typed there goes into the filter. New setting
  `connections.focus_list` (Keyboard page, on; off: the filter, as before). New command
  `connections.duplicate` (`GuiOnly`, no MCP tool): a copy right under the original as
  `<name> (2)` (the next free number; the copy of `web (2)` is `web (3)`) with every field, the
  login script, the shared credential and its own secrets, decrypted and sealed again for the
  copy's row in `connections.save`'s one transaction; a locked vault asks the master password and
  duplicates again. Not copied: the drive-bar mark, session preferences, secret-source references.
  In the manager: Shift+F5 and a *Duplicate* button; the copy's name opens to change.

## [0.7.0] - 2026-10-26

### Added

- **Linux package for 64-bit ARM.** `scripts/package-linux.sh --arch arm64` cross-compiles for
  `aarch64-unknown-linux-gnu` with Debian's `gcc-aarch64-linux-gnu` (linker in
  `.cargo/config.toml`, target in `rust-toolchain.toml`) into
  `artifacts/linux/rcommander-<version>-linux-arm64.tar.gz`; `--arch x64` stays the default.
- **Total Commander's colours and list font come with its import** (RC-050-14), on the owner's
  wish: `import.total_commander` has a fourth part `look` (`TcParts::look`, on; MCP parameter
  `look`) that reads `[Colors]` into the light look and `[ColorsDark]` into the dark one (text,
  background, second background, cursor, cursor text, marked names; Total Commander's decimal
  `COLORREF`, `-1` and `ThemedCursor` left alone), its colours by file type (`ColorFilterN`,
  appended to the rules there, a known mask replaced in place, saved-search filters skipped, at
  most 64), and the file lists' font of `[AllResolutions]` (points times 4/3 as rCommander's
  size). The preview lists each as a row of its own (`TcLookRow`, keys `colour.<look>.<token>`,
  `rule.<N>`, `font.list`); the import writes through `settings.set`. New skip codes `inverse`,
  `colour_invalid`, `search_filter`, `too_many`.

### Changed

- **Packing, unpacking, checksums, synchronizing and multi-rename run at once** (RC-010-28), on
  the owner's wish after F7 waited behind a copy: `archive.extract`, `archive.pack`,
  `checksum.queue`, `multi_rename.apply`/`undo` and the sync jobs (`Engine::sync_jobs`) go in
  `AT_ONCE` - outside the queue's lists, in no lane - instead of the default list, where they
  waited behind every copy to the same drive. A sync's jobs run as one batch, one after the
  other, so its order holds. New setting `queue.tools_at_once` (on); off, they are queued as
  before (`Engine::tool_list`).

## [0.6.1] - 2026-10-25

### Added

- **Paste a clipboard image into a terminal as a file path** (RC-040-08), on the owner's wish to
  give Claude Code a screenshot, also on an SSH server, where Claude Code reads the server's
  clipboard: the new command `terminal.paste_image` (Ctrl+Alt+V, `"when": "always"`, changeable
  in Shortcuts; `GuiOnly`, no MCP tool) has the window read the clipboard's `CF_DIB`, turn it into
  a PNG (`platform::clipboard_image`, the `image` crate) and `Engine::place_terminal_image` write
  it where the terminal's program reads it - the temp folder for a local shell, the same file under
  `/mnt/...` for WSL, `/tmp` on the server over SFTP for an SSH shell, without asking - and the
  path is pasted (quoted when it holds a space). The files go when the terminal closes or its
  program ends; local ones a crash left go a day later. New setting `terminal.paste_image` (on),
  `EngineEvent::PasteImage`. Windows only for now. `/tmp` on a server is shared: an image's name
  holds 128 random bits, the file is made exclusively (a file or link put there first stops it)
  and set to `0600` before the picture goes in (`rand`, already in the workspace, now in
  `rc-engine`).

### Changed

- **Version 0.6.1**: pasting a clipboard image into a terminal as a file path (RC-040-08) gets a
  package of its own, for Windows and Linux. `scripts/set-version.sh 0.6.1`, the first version it
  cut a changelog section for; the packages are `rcommander-0.6.1-windows-x64.zip` and
  `rcommander-0.6.1-linux-x64.tar.gz`.
- **The changelog has version sections** (owner 2026-10-25): `scripts/set-version.sh X.Y.Z` cuts
  what `[Unreleased]` holds into `## [X.Y.Z] - <date>` below a new, empty `[Unreleased]`
  (`scripts/lib/changelog.sh`, test `scripts/tests/changelog.sh`); a version already cut is left
  alone. Cut by hand once for 0.6.0, which holds everything before it. Rule in `AGENTS.md`.

## [0.6.0] - 2026-10-25

Everything up to and including 0.6.0: the versions before it were not cut into sections of their
own; from here on `scripts/set-version.sh` cuts `[Unreleased]` at every version.

### Added

- **Copy from a terminal as in Windows Terminal** (RC-040-07), on the owner's report that
  neither Ctrl+C, a right click nor selecting copied anything (only Ctrl+Shift+C did): Ctrl+C
  copies selected text and clears the selection, without a selection it still interrupts; a
  right click copies a selection and clears it, without one it pastes (Windows); copy on select
  is optional. New settings `terminal.copy_ctrl_c` (on), `terminal.copy_right_click` (on) and
  `terminal.copy_on_select` (off), Terminal page, not protected; `rc_term_widget::CopySettings`,
  read by the window (`app/terminal_copy.rs`) and handed to every terminal. No new command or MCP
  tool: the settings go through `settings.get`/`settings.set`.
  Ctrl+V pastes the clipboard's text as Windows Terminal does, on the owner's report that Claude
  Code started in a terminal answered Ctrl+V with "No image found in clipboard": the widget sent
  it as `^V`, which PowerShell turns into a paste itself but Claude Code takes for an image
  paste. With no text on the clipboard Ctrl+V still goes to the program. New setting
  `terminal.paste_ctrl_v` (on), `CopySettings::ctrl_v`.
  Copying inside Claude Code (which takes the mouse) reached no clipboard: a program's OSC 52
  copy (`Event::ClipboardStore`) was dropped by the widget's change stream, and Shift with the
  mouse still went to the program. Now OSC 52 copies reach the clipboard (reading it that way
  stays refused) and Shift with the mouse selects, as in Windows Terminal. New settings
  `terminal.osc52_copy` (on) and `terminal.shift_selects` (on); `rc_term_widget::Event::Copy`.

- **MCP: executing calls allowed for a while on one terminal or connection** (RC-010-27), on the
  owner's wish not to be asked 20 times for 20 commands: the question of `terminal_send_input`
  and `ssh_exec` offers "Allow here for N min", bound to the MCP session, the tool and the
  `terminal` or `connection_id` the call names; another terminal, server or session asks again,
  other executing tools and destructive ones always ask (the engine refuses an offer the class
  does not allow). New setting `mcp.ask.exec_session_minutes` (MCP page, 30, 0-480, protected;
  0 never offers it). The grants moved from `rc-mcp` into the engine (`mcp_grants.rs`, at most
  256): `Engine::mcp_grants`, `EngineEvent::McpGrantsChanged`; the status bar shows
  "MCP: N allowed without asking", a click takes them all back with the new `GuiOnly` command
  `mcp.revoke` (also in the command palette; coverage: omitted). `McpQuestion` and `McpAsk` carry the offer
  (`McpSessionOffer`). `CursorView` moved to `state/panel_id.rs` (500-line limit).
  `Engine::dispatch` boxes the future of its one `match`: in a debug build it sat inside every
  caller's future, and the new command pushed a harness test past the 2 MiB stack of its thread
  (`a_key_removed_elsewhere_leaves_the_table_at_once` needed 1984-2048 KiB before, 1536-1792
  KiB boxed).

- **Terminal programs end with the terminal and with rCommander** (RC-040-06), on the owner's
  report that shells outlived a closed rCommander: on Windows a local or WSL terminal's program
  goes into a job object of its own (`rc-term/src/local_pty/job.rs`) with
  `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`; closing the terminal ends the job, and Windows closes the
  handle when rCommander ends - also after a crash or from the task manager. New setting
  `terminal.end_programs_on_close` (Terminal page, on): off, the job lets what the shell starts
  break away, so only the shell ends. New `unsafe` exception in `rc-term` (`windows-sys` job
  functions); no new command or MCP tool.

- **Login-script editor, clearer** (RC-050-13), on the owner's question where sudo's password
  goes: a Send secret step chooses its secret in a pick list (the connection's password or one
  stored with the script); a hint says where to store another one while none is; a warning marks a
  Send secret whose step before is no Wait for a password prompt (`Draft::secret_warning`,
  sample prompts in `PASSWORD_PROMPTS`) - the secret could be typed into the shell. New setting
  `login_scripts.warn_secret_prompt` (Terminal page, on, not protected). The steps are numbered
  cards joined by a line beside each card, their kinds in one column, "Press Enter after" a
  checkbox, Up/Down arrow icons (`layout::glyph_button`, two new glyphs in the icon font) disabled
  at the ends; Save, Delete and Close are one button row at the bottom (Delete at the
  left). No new command or MCP tool.

- **Menu bar on Linux** (RC-080-33), on the owner's report that Linux had no way to the settings:
  where no system menu is attached (Linux, macOS until its own), rCommander draws the menu bar
  itself - the same menus `menu_bar::build` makes for the Win32 menu, a choice the same
  `MenuBarMsg::Chosen`. Titles above the drive bar, the open menu a card like the context menu;
  Alt with a title's letter opens it, the arrows, Home/End, Enter or an entry's letter, Escape and
  F10 work as in a Win32 menu (Alt alone does nothing). Follows `appearance.menu_bar` and
  `keys.context_menu_shortcuts`; no new command or MCP tool.

- **Space keeps the cursor** (RC-020-13), on the owner's request: setting
  `selection.space_moves_down` (Folders page, on by default). Off, Space flips the selection of
  the entry under the cursor (and counts a folder) without moving on; Insert always moves on.
  `panel.select_and_size` reads it; no new command or MCP tool.
- **Shared credentials** (RC-050-12), after Remote Desktop Manager: an entry of the connection
  tree with a user, password, private key and passphrase, kept once; any number of connections
  point at it, so a password changed once is every one's. Migration 0018: table `credentials`
  (durable) with the secret columns of a connection, sealed for `"credentials/<column>/<id>"` and
  listed in `SECRET_COLUMNS`, so a new master password re-encrypts them in the same transaction;
  `connections.credential_id` (`ON DELETE SET NULL`). `resolve_secret` follows the link before
  the connection's own secrets and sources; a connection without a user of its own logs in as
  the entry's (an FTP password login still names its own). New commands `credentials.save` (fields and secrets in one
  transaction), `credentials.move`, `credentials.delete`; `connections.save` takes `credential`;
  `connections.list` lists the entries per folder; `TreeItem::Credential`; code
  `credential_not_found`. The manager shows them with a diamond, "New credential" under the
  tree, a form of name, user and secrets, a "Credential" choice in a connection's form and a
  delete question that counts the connections using it. Protected setting
  `vault.shared_credentials` (on). MCP: `credentials_save`, `credentials_move`,
  `credentials_delete`; an agent never stores an entry's secret, changes its user or points a
  connection at one (`gui_only`), and a connection on an entry keeps its endpoint from an agent
  (`endpoint_change_needs_gui`). Not yet: RDM's credential entries in the RDM import, and the
  link in the configuration export.

- **The Windows Credential Manager as a secret source** (RC-100-37), built into the
  core: under a stored connection's form "Secret source" offers "Windows Credential Manager"
  beside the vault and the plugins. A search lists the generic credentials by target, user and
  comment (never the blob, `CredEnumerateW`); a connect reads the mapped target's blob
  (`CredReadW`, UTF-16LE or UTF-8 told apart by its NUL bytes) into a `SecretString`, the
  buffer overwritten before `CredFree`. Read only; creating and changing entries stays with
  Windows. New protected setting `vault.wincred_source` (on); other platforms offer no such
  source and answer `secret_source_missing`. New code `secret_source_entry_missing` for a ready
  source that lacks the entry (also a plugin's `not_found`). `windows-sys` gains
  `Win32_Security_Credentials`.

- **Masked plugin settings** (RC-100-36). A plugin's text setting can be
  `masked = true`: the Plugins page types it hidden, `plugins.list` over MCP answers `[redacted]`
  for its value (`PluginSettingInfo::masked`). The Plugins list marks a secret source that does
  not answer (locked, not answering, no licence, failed; `secrets.sources`).

- **A connection's secret from a password manager** (RC-100-34). A stored connection's password,
  private key or passphrase can come from an installed secret-source plugin (RC-100-33) instead
  of the vault: under the form, "Secret source" offers "Vault" or each source with its state; a
  source opens a search (titles, users, addresses), a picked entry is mapped at once. Only the
  reference is stored (migration 0017, `secret_sources`, durable); `resolve_secret` asks it before
  the vault, at every connect, the value on the scrub list. A source that fails is named:
  `secret_source_locked`, `_unreachable`, `_unlicensed`, `_failed`, `_missing`. New commands
  `secrets.sources` and `secrets.source_search` (Read, MCP `credential_sources_list`,
  `credential_sources_search`, never a value) and `secrets.source_map`, `secrets.source_unmap`
  (`GuiOnly`). A mapped connection's endpoint changes only in the window; the MCP server's port is
  refused to every source. An export carries the references (`sources`), never a source's value;
  an imported row with references waits for a tick (`secret_sources`).

- **A rule by file type colours the extension too** (RC-100-43; owner, 2026-10-22: "bei einem
  colours by file type sollte auch der filetype/extension dann auch die farbe bekommen nicht nur
  der name selbst"). In the full view the extension column takes the rule's colour with the name;
  sizes, dates and a marked row keep theirs (`file_list/rows.rs`, `value_colour`).

- **The colour dialog on the Colours tab** (RC-100-43). On Windows "Choose..." beside every colour
  and "..." at each rule's light and dark colour open the system's colour dialog
  (`ChooseColorW` through winsafe, `platform/colour_picker.rs`) on the colour in force: the basic
  colours, the spectrum and sixteen custom colours kept for the session. It runs on a thread of
  its own, owned by the window in front; the colour chosen goes into the field or the rule. Other
  platforms keep typing `#rrggbb`. The tab's messages move to `colours_page.rs`.

- **Colours as in Total Commander** (RC-100-43). Settings, Appearance, tab *Colours*: per light
  and dark look the lists' text, background and second background, the cursor in both panels and
  its text, marked names and the accent, each a swatch, `#rrggbb` (empty: the look's own) and
  Reset, with a preview of the list and a warning for every pair below WCAG AA (4.5:1). Colours by
  file type: rules of Total Commander masks with a light and a dark colour, the first match
  colouring the name (`appearance.colour_rules`), moved up and down, added and removed in the tab.
  The colours apply to the panels and lists only (new tokens `list_fill`, `list_text`,
  `list_text_secondary`, `cursor_text`, `marked`), never to the dialogs. New setting kinds
  `colour` and `colour_rules`; the settings list moves to `schema/list.rs`; `rc_engine::Mask`
  re-exports the selection masks.

- **A more readable queue window, F2 for the background** (RC-010-26). A running job is marked by
  an accent stripe and its state in the accent; the file it is on stands under its path, and its
  bytes, speed and time left at the right edge. With more than one job running, the line under
  the list shows how many run and their speed together (setting `queue.total_speed`, on). The
  lane column is left out while every job shares one lane (`queue.hide_single_lane`, on). F2 in a
  job's progress window sends it to the background like Esc; the button reads "Background (F2)".
- **Roadmap: colours as in Total Commander** (RC-100-43): own colours for the file list, cursor and
  marks per theme, and colours by file type.

- **Secret sources in the plugin contract** (RC-100-33). Contract `rcommander:plugin@0.3.0` adds
  the world `secrets-plugin` (`status`, `search` without values, `get` of one secret) and the
  interface `http`, granted to a secret source as one port of this machine
  (`net_http = { loopback = <port> }`): plain HTTP to `localhost`, `127.0.0.1` or `[::1]` on that
  port only, never rCommander's MCP port, no redirect followed, the answer capped. The host's
  `SecretsPlugin` runs each call in a fresh store, validates entries and hands the value on as a
  `SecretString`; the install preview names the port, so an update that moves it asks again.
  `rcommander plugin new --type secrets` writes a working secret source, and conformance asks it
  `secrets_no_service`. The host still runs plugins built against 0.1.0 and 0.2.0; the bundled
  viewers are rebuilt against 0.3.0 with a patch version each and no other change. rCommander
  does not ask a secret source yet (RC-100-34).

- **Access keys in the remaining dialogs** (RC-080-16). Alt with the underlined letter now also
  works in the properties, pack and unpack, checksum, database, connection manager and import,
  login-script, queue, find files, compare and synchronize, map network drive, hotlist and
  quick connect dialogs, on the copy dialog's options and on the settings' MCP, About, Fonts,
  Plugins and Keyboard > Shortcuts pages (the search, Change key, Add key, Remove key, Reset,
  Reset all; while a key is recorded, every letter is the recording's). A checkbox toggles on its letter, and the letter of a caption gives its text
  field, pick list or option group the keyboard, as in Windows. Building blocks:
  `theme::layout::check`, `caption`, `keyed`, `marked_icon_button`, `focus::Stop::field` and
  `Stop::pick`; the connection manager follows the ring after an access key as after Tab.

- **Linux package script.** `scripts/package-linux.sh [--profile release-test]` builds the
  bundled plugins and `rcommander` natively and packs them like `package-windows.sh` into
  `artifacts/linux/rcommander-<version>-linux-x64.tar.gz`.
- **A plugin's picture and text in one document** (RC-100-29). A viewer plugin's document may
  offer `image` beside its text; **7** and the list in the title row switch between them, the
  picture with the built-in image view's zoom, fit, rotation and background. Each output has a
  temporary file of its own and its own limits; the first one is written before the Lister or
  Quick View shows the file, the other only on the first switch to it, off the UI thread, with
  the plugin's session kept open meanwhile. A second output that fails is a notice and its view
  goes; the first goes on working. A raw `rgba:<w>x<h>` raster is a picture now (its length
  checked against its size, scaled down beyond `viewer.picture_megapixels`), so the bundled SVG
  viewer shows its drawing first and the source on **7**. `PluginDocument::output_path` is
  `text_path`, with `picture`, `write_text` and `write_picture` beside it.

- **Keyboard shortcuts in the settings** (RC-100-21). The Keyboard page has two tabs: General
  (F10, access keys, the menus' keys) and Shortcuts, Total Commander's hotkey editor: every key
  in one table (action, key, where it applies, changed or locked) with a search by name or key;
  Change key and Add key take the next key pressed, Remove key, Reset and Reset all. A key
  another row holds asks before it moves; the keys the window keeps - Tab, Escape, Alt with a
  letter or digit, the `"window"` rows - are refused with the reason, shown in a tooltip.
  Only the deviations from the standard are stored, in the protected setting `keys.overrides`
  (`Ctrl+K=copy F5=`, no migration), so later standard keys still arrive and a row a newer
  version no longer has is left out; they go with the settings of `config.export` and come
  back unticked with `config.import`. The engine builds the keymap in force
  (`Keymap::with_overrides`, `Engine::keymap`); new commands `keymap.list` (Read, MCP
  `keymap_list`) and `keymap.set` (`GuiOnly`). The window reads it at the start and after a
  change: the menu bar is relabelled, the palette, the context menus and the function-key bar
  show the keys in force, a binding without a key stays in the palette, and a context-menu
  entry follows its moved key.

- **Plugin settings in the contract, `rcommander:plugin@0.2.0`** (RC-100-14). A new interface
  `settings` (`setting(name) -> option<string>`, after rDownloader's `destination-settings`) in
  the viewer world: a plugin reads its own `[[settings]]` - the person's value from the Plugins
  page while the manifest accepts it, else the default; `none` for an undeclared name. The
  engine hands the stored `plugin.<id>.<key>` values to each viewer when it loads them
  (`ViewerOptions::settings`), so a change holds from the next file opened. A component may
  import `settings` only under 0.2.0 with `[[settings]]` declared, refused otherwise when
  packaged, installed and loaded. `SUPPORTED_API_VERSIONS` is `0.1.0`, `0.2.0`: the host links
  the interfaces and finds the `viewer` export under the manifest's version, so a 0.1.0 package
  still installs and runs; the import check compares the version too. The JSON viewer 0.2.0
  reads `format` (`pretty` indents), the SDK's viewer template reads its new `separator`
  setting; `ViewerHost::setting` and `MemoryHost::settings` for native tests.

- **The bundled shell script viewer** (RC-100-18): `plugins/shell-viewer/`
  (`rc-plugin-shell-viewer`, contract 0.2.0 without `settings`) for `.sh`, `.bash`, `.zsh`,
  `.ksh`, the dot files `.bashrc`, `.bash_profile`, `.profile`, `.zshrc`, and scripts without an
  extension by 16 shebang magics, `probe` declining a shebang that names no shell. `highlighted`
  only: keywords and `[[ ]]`, builtins and function names, variables and assignment names,
  strings with their expansions coloured inside, heredocs (`<<EOF`, `<<-EOF`, `<<'EOF'`) with
  their marker, numbers, comments and the shebang, operators and redirections, brackets, and a
  quote left open at the end as `invalid`. The line index keeps the lexer's state per
  checkpoint - open quotes, `$(`/`${`/`$((`/backtick/`case` frames, the heredoc and its marker
  hash, a `\` continuation - so `tokens` starts at any of them; invalid UTF-8 is written as
  U+FFFD with token offsets counting the text written. One streamed pass, an index of at most
  8 MiB; tested natively up to 8 MiB, 100 MiB as an ignored test.
- **The bundled YAML viewer** (RC-100-16): `plugins/yaml-viewer/` for `.yaml` and `.yml`, built
  as the JSON viewer is (one streamed pass, a bounded line and structure index, no dependency).
  `highlighted` colours keys, strings and block scalars, numbers, literals, comments, document
  markers and directives, anchors, aliases and tags, indicators and errors; a lexer state per
  checkpoint (block scalar, quoted scalar, flow depth) lets `tokens` start at any checkpoint.
  `tree` unfolds block mappings and sequences by indentation, shows a flow collection, block
  scalar or alias as one shortened value, several documents as `document n`, never resolves
  anchors or aliases, and names the first indentation error or tab in the indentation with its
  line and column. Contract `rcommander:plugin@0.2.0` without `settings`.
- **The bundled CSV viewer** (RC-100-17): `plugins/csv-viewer/` (`rc-plugin-csv-viewer` 0.1.0)
  for `.csv`, `.tsv`, `.tab` and `.psv`, built as the JSON viewer is (one streamed pass, a
  bounded line and record index, no dependency). `highlighted` gives every column its own colour
  - the eight classes `key`, `string`, `number`, `keyword`, `type-name`, `function`, `literal`,
  `operator` in turn - separators `punctuation`, a broken field (text after the closing quote, a
  quote never closed) `invalid`; the line checkpoints keep the quoted state and column, so a
  field over several lines keeps its colour. `tree` lists `row <n>` per record with its first
  fields, unfolded into the fields named by the header (`column <n>` without one), in ranges past
  1000. Settings `separator` (`auto`: the extension, else the separator found equally often on
  every line of the first 32, else the most frequent), `header` (`auto`: no field of the first
  record a number) and `encoding` (`auto`: UTF-8 when valid, else Windows-1252, the table in the
  plugin); the text handed over is always UTF-8. Contract `rcommander:plugin@0.2.0` with
  `settings`.
- **XML viewer as a bundled plugin** (RC-100-15): `plugins/xml-viewer/` (`rc-plugin-xml-viewer`,
  contract 0.2.0) for `.xml`, `.xsd`, `.xsl(t)`, `.rss`, `.atom`, the MSBuild/NuGet files,
  `.resx`, `.xaml`, `.config`, `.manifest` and `.plist`. `highlighted`: element and attribute
  names, values, CDATA, comments, PIs/DOCTYPE, entities and punctuation as token classes, a
  construct over several lines coloured as one (the line index keeps the lexer's mode per
  checkpoint); the setting `format` (`as_is`/`pretty`, an element a line). `tree`: a node per
  element (start tag cut, the text of a leaf as its value), ranges of 1000, the first
  well-formedness error as a node with line and column. No DOM: one streamed pass, an index of at
  most 16 MiB; tested natively up to 8 MiB, 100 MiB as an ignored test.
- **Plugin SDK, `rcommander plugin ...` and the bundled JSON viewer in the package** (RC-100-12,
  with RC-100-11's guest binding; stage 1 of `docs/plugins.md`). `sdk/`: the viewer template (CSV
  and TSV as a Markdown table, text as the fallback, its tests run by `cargo test`), `README.md`
  and the CI workflow `ci/plugin.yml`, MIT. `rcommander plugin new --type viewer` writes the
  template - compiled into the executable - with its own UUIDv7, Ed25519 key pair and a
  `.gitignore` that keeps the key out; `package` (with `--defaults` for the shared fields of
  `plugins/metadata.toml`), `verify`, `conformance [--json]` (the package, the world and the
  question `viewer_empty_source`; exit 1 on a failure) and `keygen`, over `rc-plugin-host`'s new
  `check_package` and `complete_manifest`. The JSON viewer's `src/guest.rs` (wasm32 only,
  wit-bindgen 0.62); its failure code moved under its id. Scripts `build-plugins.sh` (component,
  import check, signed package with the development key from outside the repository,
  conformance), `check-sdk-templates.sh`, `wit-reference.sh`, `check-plugin-imports.sh`,
  `plugin-manifest-defaults.sh`; the three compile-free checks in `check.sh --preflight`;
  `package-windows.sh` puts the signed packages into `plugins/` of the zip; `set-version.sh` keeps
  the SDK's `min_app_version` and CI pin.
- **Plugin packages, signatures, installation and the Plugins page** (RC-100-09; stage 1 of
  `docs/plugins.md`). `rc-plugin-host` reads and writes `.rcplug` packages (manifest, component,
  Ed25519 signature over the length-prefixed digest, locales), verifies them against the
  compiled-in development key `rcommander-dev-v1` and keys confirmed on first use (a `key_id`
  pinned to its key), refuses revoked keys, withdrawn digests and imports the manifest does not
  grant, installs atomically into `<data dir>/plugins/<id>/<version>/`, installs the bundled
  packages from `plugins/` beside the executable, sweeps leftovers at the start, keeps versions
  with rollback and holds a version an open viewer uses (`installed::list`, `installed::hold`);
  library functions for `rcommander plugin keygen|package|verify`. Migration 0016: `plugins`,
  `plugin_keys`, `plugin_digest_revocations` (durable) and `plugin_executions` (retained, written
  by every plugin call). Commands `plugins.list` (MCP `plugins_list`) and the GUI-only
  `plugins.preview`, `install`, `enable`, `disable`, `rollback`, `resume`, `remove`. Settings ->
  Plugins: the plugins with their state, Install... with a preview, versions, own settings and
  log; protected settings `plugins.enabled`, `crash_limit`, `viewer_output_limit_mib`,
  `associations`, `development_mode` (and `viewer_token_colors`, moved here). Threat model
  `docs/security/plugins.md`.
- **Lister and Quick View open files with their viewer plugin** (RC-100-13; stage 1 of
  `docs/plugins.md`). `rc-engine`'s new `plugins/` adapter (after rDownloader's
  `PluginSet`/`ClaimedPlugins`) loads the installed, enabled viewer plugins
  (`rc_plugin_host::installed`, with the engine's execution log and each plugin's shared health)
  when a viewer first needs them and again after a `plugins.*` setting changed, holds a plugin's
  version folder while its document is open, claims a file by `[match]` without
  running a plugin (`plugins.associations` first, images and Markdown built in unless assigned,
  then the first plugin by name), and opens it off the UI thread: `probe`, `open` with the
  window's theme, the text or picture into a session file (capped at
  `plugins.viewer_output_limit_mib`, removed with the document) that the Lister reads as any
  file, its lines counted while written so the window's line starts become the line numbers
  `tokens` asks by. The source streams from any backend through the viewer's file window.
  Sensitive files - what `rc_mcp::sensitive_path` refuses, or a private key in the head - never
  reach a plugin. Each Lister carries a stop flag raised when it goes, so Quick View moving on
  or closing the Lister ends the plugin's running call (`should-stop`, then the epoch). A
  crashed, timed-out or suspended plugin leaves the built-in viewer with a notice; F2 opens a
  plugin's document again through its plugin. `error.plugin_*` texts for every host code.
  `rc-plugin-host` exposes its test bed behind a `testbed` feature (with a `source.read-at`
  echo) for the adapter's tests. No new command; `docs/mcp-coverage.md` unchanged.
- **Viewer: coloured text, a tree and several views per document** (RC-100-10; owner,
  2026-10-20). Lister and Quick View draw a viewer plugin's document against a GUI-side model
  (`app/viewer/document.rs`) that RC-100-13 fills from the plugin runtime: views `Text`,
  `Highlighted`, `Markdown`, `Image`, `Tree`, the first shown; `7` and a list of views in the
  title row switch them. Coloured text lays token spans (WIT `token-class`, UTF-8 bytes in their
  line) on the Lister's own text through an iced highlighter, so wrap, search, selection, copy
  and the text size stay; spans are asked only for the lines on screen, once each, never waited
  for, and invalid ones are dropped. The tree unfolds by click and by Right/Left as in the
  Explorer, its children asked once, bounded in depth, nodes and text. Theme tokens `syntax.*`
  (Light+/Dark+, 4.5:1 on `surface`); setting `plugins.viewer_token_colors` (on, Appearance) in
  the new protected schema `plugins.*` - `settings.set` refuses every `plugins.*` and
  `plugin.*` key. No new command; `docs/mcp-coverage.md` unchanged.
- **Text size in the viewer with Ctrl+wheel, Ctrl++ and Ctrl+-** (RC-020-12; owner,
  2026-10-20). Lister and Quick View make the text, binary, hex, DOS and Markdown views a step
  larger or smaller (6 to 72 pt; 1 pt up to 16, wider above), Ctrl+0 goes back to the viewer font
  size; Ctrl++ is also Ctrl+=, Ctrl+Shift+= and Ctrl+NumAdd, Ctrl+- also Ctrl+NumSubtract. The
  size stays with its window through N and P and with Quick View as its cursor moves; the top
  line stays on top and the preview keeps its place. In the image view the same keys and
  Ctrl+wheel zoom the picture, Ctrl+0 fits it. The status line names the size. Settings
  (Appearance): `viewer.text_zoom` (on) and `viewer.text_zoom_keep` (`window`, or `setting` to
  store the size as `viewer.font_size`, which now reaches 6 to 72). The `+` key of the main
  block is the chord key `Plus`, so Ctrl++ works on a German layout. No new command; MCP reaches
  the settings through `settings_get`/`settings_set`.
- **Plugin interface design, approved** (RC-100-01; owner, 2026-10-19).
  `docs/plugins.md` designs rCommander's plugins for every Total Commander category (lister,
  packer, file system, content) and beyond (connection types, secret sources, commands, compare)
  on rDownloader's plugin system, copied and adapted: signed WebAssembly components, one WIT
  world per kind, no WASI and no file system, capabilities only from the manifest, bytes through
  host-provided sources and sinks; a native host process only for TC's DLLs. With what is taken
  over from where, the answers to the limits of components, signing, lifecycle, MCP, the SDK with
  one working scaffold per kind, the new dependencies and a staged plan with its tests.
  `docs/adr/0003-plugins-wasm-and-a-tc-host.md` records the owner's choice (accepted). No code yet.
- **Names sort like Windows, like Linux or by the panel's target** (RC-010-02; owner,
  2026-10-19). `sort.names` (Settings, Folders): `windows` - Windows' word sort as Total
  Commander shows it, the default -, `linux` - the byte order of `ls` in the C locale, capitals
  first -, or `by_target` - Windows' on this Windows machine's drives, Linux' on SSH and FTP
  servers, inside WSL and in an archive lying there (`sort::names_for`). `sort.numbers_by_value`
  (on by default) compares runs of digits by their value in both. The engine holds both for the
  process (`sort::set_names`), reads them at the start and sorts both panels again when one
  changes.
- **Tabs are dragged to another place, and the tab menu shows its keys** (RC-010-24; owner,
  2026-10-19). A tab dragged within its tab bar goes where an accent bar marks it, as in Total
  Commander; a click still shows the tab, Escape or leaving the bar cancels, locked tabs move too,
  and Ctrl+Up/Ctrl+Down move a tab in the list of tabs (Ctrl+Shift+A). The order is the engine's
  (`tabs.move`, MCP `tab_move`) and survives a restart. A tab's menu shows each entry's key from
  the keymap on the right ("Close tab  Ctrl+W"), through the helper the file list's and the
  queue's menus now share (`app/context_menu/keys.rs`). Both can be switched off:
  `tabs.drag_reorder` (Settings, Folders) and `keys.context_menu_shortcuts` (Settings, Keyboard),
  on by default.
- **Access keys in the dialogs** (RC-080-16; owner, 2026-10-19). The buttons of the copy, move,
  delete and progress dialogs, the conflict and error questions, the quit question and the
  settings dialog (Apply, the Import/Export and Host keys pages) underline one letter, as in
  Windows and Total Commander: Alt with the letter presses the button, the letter alone does
  while a button or checkbox has the focus ring. The letters are marked with `&` in
  `locales/en.json`; the underline shows while Alt is held, or always with
  `keys.underline_access_keys` (Settings, Keyboard; off by default). `theme::mnemonic`, the
  window-wide `mnemonic::Scope`, `theme::focus::Stop::letter`.
- **Hidden and system entries carry a `!` on their icon** (RC-010-02; owner, 2026-10-19), as in
  Total Commander: while hidden files are shown, the icon of a hidden or system file or folder is
  faded with a red `!` over it (`appearance.mark_hidden`, Settings, Appearance, on by default).
- **The quick search can filter** (RC-010-08; owner, 2026-10-19). With `quick_search.filters`
  (Settings, Folders; off by default) the quick search hides every file and folder its text does
  not find instead of only moving the cursor, as Total Commander's quick filter does: its text
  becomes the filter of the names it would find (`quick_search::quick_pattern`, start or
  anywhere), a character no name continues with is not taken, Enter keeps the filter and Escape
  lifts it.
- **Project foundation** (RC-000-01, RC-000-03). Repository infrastructure taken over from
  rDownloader (toolchain, `scripts/check.sh`, worktrees, Windows packaging from WSL, agent setup,
  repo lints), the architecture and development documentation, ADR 0001 (UI toolkit, proposed)
  and ADR 0002 (storage and secrets), the feature list against Double Commander, the roadmap with
  job files for milestones 0.0 to 0.8, and the wiki skeleton.
- **File system and database** (RC-000-04). `rc-vfs` defines the async `Vfs` trait (list, stat,
  read and write streams, mkdir, rename, delete, set attributes), `VfsPath` and typed errors with
  stable codes, and the `local` backend (long paths, UNC, `\\wsl.localhost\<distro>`, links,
  hidden files). `rc-db` opens `rcommander.db` over sqlx with checksum-pinned migrations
  (`scripts/migration-pin.sh`), one serialized writer and typed settings (migration 0001).
- **UI spike** (RC-000-02). An iced 0.14 window with two virtualised panels, keyboard
  navigation, a Fluent-like light and dark theme following the system, and an `iced_term`
  terminal per panel (Ctrl+T); results and measurements in ADR 0001 (accepted on Linux).
- **Engine core and MCP server** (RC-000-05). `rc-engine` holds the two panels and the command
  registry every action goes through (`panel.list_dir`, `panel.get_state`, `panel.navigate`,
  `panel.set_cursor`, `panel.toggle_selection`, `panel.switch_active`) and announces each change
  as an event. `rc-mcp` serves them as MCP tools over stdio (`rcommander mcp`, headless or
  forwarded to a running app) and Streamable HTTP on 127.0.0.1 (bearer token, Host/Origin check),
  with a per-class policy, single-use confirmation codes and credential masking on every answer.
  `docs/mcp-coverage.md` is generated by `scripts/mcp-coverage.sh`, checked in the preflight.
- **WSL distribution detection** (RC-010-04). `rc_vfs::wsl` lists the installed distributions
  from `wsl.exe --list --quiet` (UTF-16LE with or without BOM, NUL padding, CRLF or LF, UTF-8),
  marks the default and the WSL version from the registry, roots each at
  `\\wsl.localhost\<distro>\` (`\\wsl$` before build 21354) and lists nothing - no error - when
  WSL is missing, switched off or does not answer within 3 s. The list is kept; commands
  `wsl.list_distros` and `wsl.refresh`, MCP tools `wsl_list_distros` and `wsl_refresh`.
- **Terminal sessions** (RC-040-01). `rc-term` runs a local shell in a pseudo-terminal (ConPTY on
  Windows; pwsh, Windows PowerShell and cmd detected there, the login shell, bash, zsh and sh
  elsewhere) behind a `TermBackend` trait that WSL and SSH will share, feeds its output into
  alacritty_terminal and reads the screen back as text. The engine gains `terminal.open`,
  `terminal.close`, `terminal.send_input`, `terminal.resize`, `terminal.read_screen` and
  `terminal.list`; MCP gains `terminal_open` and `terminal_send_input` (exec),
  `terminal_close` (destructive), `terminal_list` and `terminal_read_screen` (masked), whose
  confirmation codes are bound to the terminal, or the shell and folder, they name.
- **Vault** (RC-050-01). `rc-vault` encrypts single secret fields in `rcommander.db`:
  argon2id key from the master password (parameters and salt stored in `vault_meta`, migration
  0002), XChaCha20-Poly1305 per value bound to its table, column and row, a lock that drops the
  zeroized key, an idle lock (15 minutes by default), a growing delay after failed attempts, and a
  master-password change that re-encrypts every secret in one transaction. No secret stored, no
  vault, no password prompt. Engine commands `vault.status` and `vault.lock`, MCP tools
  `vault_status` and `vault_lock`; the vault cannot be unlocked over MCP.
- **Connection tree** (RC-050-02). Folders and SSH connections in `rcommander.db` (migration
  0003, no secret columns): `rc-db` validates every write (blank names, empty hosts, ports outside
  1-65535, names unique per folder, no folder moved into its own subtree, 32 levels at most) and
  answers stable error codes; `rc-engine` adds `connections.*` and `folders.*` commands with
  change events; `rc-mcp` serves them as the `connections` tool group. No tool takes or returns a
  secret, a call naming a password is refused (`secret_not_accepted`), deletes need a
  confirmation code.
- **SSH host-key trust, engine side** (RC-050-07). New crate `rc-remote` with the trust store in
  `rcommander.db` (migration 0004 `known_hosts`): fingerprints as `ssh-keygen -lf` prints them,
  the verdict trusted, unknown or changed per host, port and key type, hashed `known_hosts`
  names checked by HMAC-SHA1, and the import of `~/.ssh/known_hosts` (markers, patterns and
  broken lines reported). `Engine::check_host_key` stops an unknown or changed key with
  `host_key_unknown` / `host_key_changed` and files a question for the GUI; commands
  `hostkeys.list`, `hostkeys.remove`, `hostkeys.import_known_hosts`, `hostkeys.answer` and
  `hostkeys.replace` (the only way to swap a changed key). MCP gets `hostkeys_list` and
  `hostkeys_remove` (with a confirmation code) and no tool that trusts a key. The dialogs follow
  with the app shell.
- **GUI-only commands** (RC-050-07). A command class `gui_only` for human decisions about trust
  or secrets (`hostkeys.answer`, `hostkeys.replace`, `hostkeys.import_known_hosts`):
  `Engine::dispatch_mcp`, the only entry the MCP server uses, refuses them with `gui_only`, the
  MCP policy denies the class whatever the setting, and the coverage table omits them.
- **Import from `~/.ssh/config`** (RC-050-06). `rc_engine::import::ssh_config` reads an
  OpenSSH client configuration into plain connection candidates: literal `Host` names with
  `HostName`, `User`, `Port`, `IdentityFile` (as a path, `~` and `%` tokens expanded) and
  `ProxyJump`; pattern and negated names skipped with their reason, `Match` blocks skipped,
  `Include` with globs, cycle and depth (8) protection; anything else a warning, never a value.
  Storing into the connection tree, the preview dialog and the MCP tool follow.
- **Storage discipline** (RC-010-11). `rcommander.db` holds durable state only: every table that
  grows with use has a row and an age limit (`rc_db::RETAINED_TABLES`, settings
  `retention.<table>.*`, never unlimited), every other one a reason (`DURABLE_TABLES`), and a test
  fails on a table in neither. A sweep at start and every hour deletes in batches and gives the
  space back (`auto_vacuum = INCREMENTAL`, older files switched once). Warnings and errors are
  stored in the new `error_log` table (migration 0005; 5 000 lines and 30 days by default),
  masked and capped; `info` and `debug` never are. MCP tools `diagnostics_error_log`,
  `diagnostics_clear_error_log`, `diagnostics_get_retention`, `diagnostics_set_retention`. The
  credential redaction moved from `rc-mcp` to `rc_db::redact`.
- **Operations queue** (RC-010-06). The new crate `rc-ops` copies, moves, deletes and creates
  directories as queued jobs that work only against `Vfs` (a copy streams between any two
  backends): counting first, throttled progress with speed and time left, pause, resume and
  cancel inside a file (a cancelled file is removed), conflict and error questions with
  presets and "for all" (Total Commander's answers: overwrite, overwrite older, larger or
  smaller, skip, rename the new file automatically or to a typed name, rename the existing
  target, compare, cancel), BLAKE3 verify, kept times and attributes, one job per target backend at
  a time, and the recycle bin on Windows. Engine commands `ops.*`; MCP tools `ops_copy`,
  `ops_move`, `ops_mkdir`, `ops_delete`, `ops_list`, `ops_pause`, `ops_resume`, `ops_cancel`
  (deleting and overwriting need a confirmation code). `rc-vfs` gains `MemoryFs` for tests.
- **Archives as a file system** (RC-030-01). `rc-vfs` reads zip (zip64, CP437 or a configured
  code page for names without the UTF-8 flag), 7z (solid blocks streamed, never unpacked into
  memory), tar plain or with gzip, xz, bzip2 or zstd, and single `.gz`/`.xz`/`.bz2`/`.zst` files
  as the read-only backend `ArchiveFs` (`BackendId::Archive`): format by magic bytes, implied
  directories, a listing cache per archive. Escaping names (`..`, absolute, drive letter, UNC)
  are cleaned and marked, links shown but never followed, encrypted entries marked and refused
  with `password_required`, and limits on entry count, unpacked size and compression ratio stop
  archive bombs (`archive_limit`). The `Vfs` trait gains `open_read_seekable`; the conformance
  suite a read-only part.
- **Archives in the panel** (RC-030-02). Enter opens a zip, 7z or tar archive in the panel like a
  folder (by extension; setting `archive.enter_opens`), Ctrl+PageDown any file whose content is
  one, and `..` at its root returns onto the archive file; a typed path through an archive file
  opens it there. The path bar runs through the archive, the file list shows the packed size and
  marks encrypted entries and unsafe stored names. Archives are read-only: changes inside are
  refused (`archive_read_only`), F5 copies out through the queue, F3 reads entries through the
  `Vfs`, and Enter on a file inside hands the system a read-only copy in a temporary folder. The
  archive test (Alt+Shift+F9, `archive.test`) is a background `rc-ops` job that reads every entry
  to its end and lists damaged and encrypted ones. MCP: `archives_list`, `archives_test`;
  `navigate` opens an archive by its path; the sensitive-path guard also judges the archive file.
- **Multi-rename engine** (RC-020-01, logic part). `rc-rename` renders Total Commander's mask
  placeholders (`[N]`, `[E]`, `[A]`, `[P]`, `[G]` with ranges such as `[N2-5]`, `[C10+5:3]`,
  `[YMD]`, `[hms]`, `[U]`/`[L]`/`[F]`/`[n]`, `[[]`/`[]]`), the five case modes and plain (with
  `|` terms) or regex search and replace, optionally substituting the whole name, into a preview that flags duplicates, taken names, names the file system refuses and
  case-only changes (Windows naming rules on every file system, rule texts bounded); it orders
  the renames through temporary names (swaps, rings, case-only on NTFS) in linear time and
  derives the undo steps and the bounded undo-log record. Carrying them out, the undo log and the MCP tools follow with
  `rc-ops` (RC-010-06).
- **Multi-rename apply and undo** (RC-020-01). `multi_rename.preview` plans a rule against a
  fresh listing of any `Vfs` folder; `multi_rename.apply` plans again, renames nothing while the
  plan has a conflict, logs every step in the retained undo log `rename_log` (migration 0011,
  100 000 rows and 30 days by default) and runs them as one `rc-ops` rename job that never
  overwrites an entry and marks each step before the next; `multi_rename.undo` reverses the
  latest run as far as it got - also after a cancel or a crash - and refuses as a whole when an
  entry no longer fits. MCP tools `multi_rename_preview`, `multi_rename_apply` and
  `multi_rename_undo`; apply and undo refuse with `sensitive_path` when an old or a new name is a
  key or credential file, so no rename carries one past the guard.
- **App shell** (RC-010-01). The window is a client of `rc-engine`: two panels on the start
  directory, every key a registry command, the keymap as data
  (`crates/rc-engine/keymap/default.json`) with Total Commander 11's defaults - Tab, Enter,
  Backspace and Ctrl+PgUp, Ctrl+\ to the root, Ctrl+R to reread, Insert, Space, Ctrl+A, Ctrl+Num+,
  Ctrl+Num- and Num* for the selection - and the keys of later features reserved. A `..` row
  heads every listing with a parent, as in TC. An MCP `navigate` over stdio or HTTP moves the
  panel on screen. The MCP server runs inside the app (`mcp.http.enabled`, `mcp.http.port`) and
  the status bar shows its address. Window size, position and maximized state survive a
  restart. Ctrl+` toggles a panel's terminal (was Ctrl+T). Every visible string goes through
  `locales/en.json`, the language follows the system with English as fallback, and the repo lint
  `i18n_keys` holds keys and catalogue together.
- **WSL terminal** (RC-040-02). `terminal.open` with `shell: "wsl"` (and `distro`, a name from
  `wsl.list_distros`; WSL's default without it) starts `wsl.exe -d <distro> --cd <path>` in the
  local PTY back end, arguments passed one by one. `rc_term::windows_to_wsl_path` translates the
  panel's folder: `C:\x` to `/mnt/c/x`, the distribution's own `\\wsl.localhost` or `\\wsl$`
  share to its Linux path; another distribution's share, a network share or a relative path
  starts in `~` with a status hint (`notice`). `terminal.list` adds one "WSL: <name>" profile per
  detected distribution (none outside Windows). Without WSL the answer is `wsl_unavailable`, an
  unknown distribution `wsl_distro_not_found`; the MCP confirmation code of `terminal_open` is
  bound to the distribution as well.
- **SSH agents** (RC-050-05). `rc_remote::agent` finds the running agents - `SSH_AUTH_SOCK` on
  Unix; on Windows the OpenSSH agent service (`\\.\pipe\openssh-ssh-agent`) and Pageant, in the
  order of the setting `ssh.agent_sources` (`both`, the default, `openssh`, `pageant`) - and
  lists their keys (agent, key type, comment, SHA256 fingerprint; never key bytes) within one
  second, through russh's agent client. `agent.list_identities` and the MCP tool
  `ssh_agent_identities` (read) answer the list, or `agent_not_found`, `agent_timeout`,
  `agent_failed`. `rc_remote::agent::connect` opens an agent as the signer for the SSH login. No
  secret is stored and the vault is never touched.
- **Secrets and the master password** (RC-050-03). A connection's password, private key and
  passphrase are stored encrypted in `rcommander.db` (migration 0006). A key file (OpenSSH, PEM,
  PKCS#8, PuTTY `.ppk` v2/v3) is taken into the vault once, checked and opened with its
  passphrase, and stored with its public half in clear, so a backup of the database carries
  every key; the file is left as it is. The master password is set when the first
  secret is stored and asked for only when a connection needs one, never at start-up; removing
  the last secret offers to remove the vault. New `gui_only` commands `secrets.set`,
  `secrets.import_key`, `secrets.clear`, `vault.create`, `vault.unlock`, `vault.change_password`
  and `vault.remove`, the events `SecretNeeded`, `VaultUnlocked`, `VaultUnused` and
  `VaultRemoved`, and `has_password`, `has_key`, `has_passphrase` and `key` (type, fingerprint,
  comment) on every connection. MCP masks
  every secret known in the unlocked session word for word; a canary test finds none in the log,
  the answers, the events or the database file. The dialogs follow with the connection manager.
  `connections.import_ssh_config` (MCP `connections_import_ssh_config`, a dry run unless told
  otherwise) previews each host as new, update, unchanged or refused and imports the selected
  ones into "Imported from ssh config" in one transaction; migration 0007 marks imported
  connections with `import_source`/`import_key`, so a second import updates instead of
  duplicating. Only `~/.ssh/config` and `~/.ssh/config.d/*` are read (canonical path, also a
  WSL distribution's), a key file or key text anywhere stops the import, and the report never
  repeats text of the file beyond keywords and line numbers. The preview dialog follows.
- **File search, engine side** (RC-020-03, engine part). `rc_engine::search` walks any `Vfs`
  for Total Commander's Alt+F7 search: name masks (`*.rs;*.toml | *.bak;node_modules\`) or a
  regular expression, text or regex inside files (UTF-8, UTF-16 LE/BE, Windows-1252 or BOM
  detection, several in one pass; case, whole words, not containing, skip binary) streamed in
  64 KiB chunks with matches across chunk boundaries, size, date, age, attribute and kind
  filters, a depth limit, links followed only on request and then with a cycle guard. Hits come
  in a stable order; `Engine::start_search` streams hits and progress and stops on cancel. The
  command `files.search` and the MCP tool `files_search` (read) answer it page by page with a
  continuation cursor (100 hits by default, 1000 at most) and stop when the MCP call is
  cancelled. The find-files dialog, the result panel and search templates follow.
- **Compare by content and synchronize dirs, engine side** (RC-020-04). `rc_engine::compare`
  compares two files over any `Vfs`: streamed byte by byte (first differing offset, files of any
  size in two 256 KiB buffers) and, for text up to 16 MiB, line by line with the `similar` crate
  (UTF-8/UTF-16/Latin-1, ignore white space, case and line endings, side-by-side rows, jumps
  between changes, unified diff with a size limit). `rc_engine::sync` compares two trees by name,
  size, time (2 s FAT tolerance, optional one-hour DST shift) and optionally content, with
  Total Commander masks and optional subdirectories, cancellable; it proposes per row a copy
  either way or, in the asymmetric mirror modes, a delete, and turns the plan into copy, mkdir
  and delete operations - deletes only once confirmed. Commands `compare.files` and
  `compare.dirs`, MCP tools `files_compare` and `dirs_compare` (read only). Running a plan
  through `rc-ops`, the diff window and the synchronize dialog follow.
- **Checksums, split and combine, engine side** (RC-020-05, engine part). The new crate
  `rc-checksum` hashes over any `Vfs` with CRC32, MD5, SHA-1, SHA-256, SHA-512 and BLAKE3 through
  one 256 KiB buffer, writes checksum files as Total Commander does (`.md5`, `.sha`, `.sha256`,
  `.sha512`, `.blake3`, `.sfv`; one per file or one for all; `<hex> *<name>` lines that
  `sha256sum -c` checks) and verifies them per line (ok, mismatch, missing, unreadable, invalid),
  reading the GNU, BSD-tag and SFV forms by content; a name that leaves its folder is reported,
  never opened. Split writes `<stem>.001`, ... with Total Commander's `.crc` file; combine checks
  every part, the size and the CRC before it keeps the result. Every run is cancellable and
  removes what it created when it does not finish; nothing existing is overwritten. Commands
  `checksum.compute`, `checksum.create`, `checksum.verify`, `file.split`, `file.combine` and the
  MCP tools `files_checksum`, `files_checksum_create`, `files_checksum_verify`, `files_split`,
  `files_combine`. The dialogs follow.
- **Checksum, split and combine dialogs** (RC-020-05, window part). Ctrl+Shift+F9 to F12 open
  "Create checksum files" (algorithm, one file per file or one named file), "Verify checksums"
  (starts at once for the selected checksum files), "Split file" (target folder from the other
  panel, part size typed or chosen: 100 MB, 1 GB, FAT32's 4 GB minus one byte, DVD) and "Combine
  files" (`checksum.dialog`; Total Commander binds no key, rCommander has no menu bar yet). The
  work runs as an `rc-ops` job (`checksum.queue`; new `JobKind`s `ChecksumCreate`,
  `ChecksumVerify`, `Split`, `Combine`, the snapshot's `report`) in the progress window with
  pause, background and cancel; `rc_checksum::Control` can now pause and counts files and bytes.
  A check lists every line with its status and reason, a create the digests it wrote; split and
  combine report in the status bar. MCP keeps its five tools; `checksum.queue` is refused under
  MCP and both new commands are omitted in the coverage table.
- **Viewer core** (RC-020-07, engine part). `rc_engine::viewer` is the GUI-free model of F3 and
  Quick View over any `Vfs`: windows of a file through a bounded block cache (4 MiB, never the
  whole file; `Vfs::open_read_seekable` where the backend seeks), encoding detection (byte-order
  mark, UTF-16 without one, UTF-8, else Windows-1252; Latin-1 by choice), pages of lines from a
  byte offset (LF, CRLF, lone CR; long lines cut), a line index counted in steps in at most
  512 KiB, hex rows as `xxd` prints them with go-to-offset, text and hex-byte search forward and
  backward with progress and cancel, and image sniffing (PNG, JPEG, GIF, WebP, BMP, ICO). New
  commands `files.read_text` and `files.read_hex` with MCP tools `files_read_text` (256 KiB by
  default, at most 4 MiB, says whether it was cut) and `files_read_hex` (at most 64 KiB). The MCP
  side gains the sensitive-path guard `rc_mcp::sensitive_path` (rCommander's database, instance
  file and backups, private keys, key stores, `.ssh` but public keys, `known_hosts` and `config`,
  credential files; canonical path first, case ignored) refusing with `sensitive_path` - also in
  `files_checksum`, `files_checksum_create` (a folder whose files would be refused too),
  `files_checksum_verify`, `files_split` and `files_combine`, while a content search of
  `files_search` leaves such files out of its hits and counts them in `withheld` - and the mask
  replaces every private key block with `[private key redacted]` in every answer. The viewer
  window and Quick View follow.
- **FTP/FTPS file system, core** (RC-070-01). `rc_remote::ftp::FtpVfs` implements `Vfs` on
  suppaftp 12 with rustls: plain FTP, explicit (`AUTH TLS`) and implicit FTPS with `PROT P`,
  passive (`EPSV` before `PASV`, data always to the control peer) or active mode, `MLSD`/`MLST`
  with a `LIST` fallback (Unix and DOS/IIS parsers, fixtures of real answers), `SIZE`/`MDTM`/`CWD`
  for `stat`, streamed `RETR` (`REST` to resume), `STOR` and `APPE`, `MKD`, `RNFR`/`RNTO`, `DELE`,
  `RMD`, `MFMT`, `SITE CHMOD`, a small connection pool and a timeout on every step. Names follow
  `OPTS UTF8 ON` or a Latin-1 fallback. Certificates are checked against the system roots; any
  other goes to a trust hook that refuses by default (`certificate_unknown`, with the SHA-256
  fingerprint). Credentials come in as a struct; the connection tree, vault storage and MCP
  follow.
- **File list** (RC-010-02). Full view (Ctrl+F2) with a column header that sorts on a click and
  brief view (Ctrl+F1) in columns, per panel and both virtualised; sorting by name, extension,
  size or date (Ctrl+F3 to F6, again turns it around) with folders on top and names in natural
  order (`panel.sort`, `panel.set_view`). Total Commander's selection keys: Num+ "Select group"
  and Num- "Unselect group" ask for a mask (`*.txt;*.md|draft*`, files only unless it ends in
  `\`) and keep the last 20 masks for ArrowUp (`panel.select_by_mask`,
  `panel.deselect_by_mask`), Alt+Num+ and Alt+Num- by extension, Num / restores the
  selection the last file operation took, Shift with the cursor keys selects ranges. Hidden and
  system files are switched for both panels from the status line and the choice survives a
  restart (`panel.toggle_hidden`, no default key, as in TC). The status line sums the selection
  against the folder; sizes read in KiB/MiB, dates in the system locale's order. The path bar
  has clickable segments and takes a typed path. Enter and a double-click open a file with its
  system association or start a program (`file.open`, class `exec`); F2 rereads like Ctrl+R.
  MCP tools `panel_sort`, `panel_set_view`, `panel_show_hidden`, `panel_select`,
  `panel_select_by_mask`, `panel_deselect_by_mask`, `file_open`.
- **Drive bar** (RC-010-05). A bar of drive buttons above each panel, or one above both
  (`drive_bar.layout`, toggled at the bar's end, kept across restarts): drive letters with a
  symbol per kind (fixed, removable, network, optical, RAM), the installed WSL distributions and
  the saved servers of the connection tree's root level (a hint until servers open, RC-060-02).
  Each panel has a drive line with its drive's volume name and free space; Alt+F1 and Alt+F2
  open the drive menu (arrows, Home, End, Enter, a drive's letter, Escape). A drive change
  returns to the directory the panel last showed on that drive. Volume names and space are asked
  off the UI thread with a 2 s limit, a hanging drive is never asked twice at once, and network
  drives are only asked on request, so a refresh never wakes a sleeping share. Commands
  `drives.list`, `panel.change_drive`, `panel.drive_menu`; MCP tools `drives_list`,
  `panel_change_drive`.
- **Settings and theme** (RC-010-09). A settings dialog after Total Commander's Configuration
  (Settings in the status bar; pages Appearance, Folders, Terminal, Vault, Retention, MCP server;
  OK, Cancel, Apply) over a typed schema in `rc-engine` (`rc_engine::SETTINGS`): theme
  system/light/dark, the panels' start folders, the default shell of new terminal sessions, the
  vault's idle lock, the retention limits, the MCP switch and port, the rights per tool class and
  the access token (copy, new token). A stored value that does not fit counts as its default and
  is logged. The theme changes at once and follows Windows' light or dark mode while it runs; the
  accent colour is Windows' own. `settings.get` and `settings.set` with the MCP tools
  `settings_get` and `settings_set`; every `mcp.*` and `vault.*` setting is refused there for
  every caller, so an agent never loosens its own permissions. Switched off, the MCP server stops
  at once and `rcommander mcp` says so; a new token or port restarts it at once.
- **Database backup and restore** (RC-010-12). `rcommander backup <target> [--overwrite]` and the
  status bar's Database dialog back `rcommander.db` up with `VACUUM INTO` - consistent while the
  window runs and writes - into a temporary file beside the target that must pass `PRAGMA
  integrity_check` before it takes the name; an existing file is replaced only on request, a
  folder gets `rcommander-YYYYMMDD-HHMMSS.db`, Unix files are `0600`. On Windows the command
  prints to its caller's console. A restore (window only) checks the file (sound, an rCommander
  database, no newer schema), backs the current state up and swaps it in at the next start.
  Commands `db.backup` (MCP tool `db_backup`, no path: `<data dir>/backups` only), `db.backup_to`
  and `db.restore` (both `gui_only`).
- **Terminal panel** (RC-040-03). Each panel shows its files or one of its terminal sessions:
  Ctrl+Ö (Ctrl+` on a US layout, the same key as in VS Code) starts the default shell in the
  panel's folder (or returns to the running one) and back to the files, and is the only key the
  app keeps while a terminal has the keyboard - Tab, the F-keys, Ctrl+C, Ctrl+Tab go to the
  shell. Ctrl+Shift+Ö (Ctrl+Shift+`) and the `+` of the session bar ask for the shell; the bar switches and closes sessions; `exit` in the last one returns to the files
  with the exit code in the status line. Ctrl+Shift+C/V copy and paste (a right click pastes on
  Windows), text with a line break asks first, Shift+PgUp/PgDn and the wheel scroll the history.
  The widget is `rc-term-widget`, iced_term 0.8 forked to draw the engine's `rc-term` session
  (no PTY of its own; draws inside clipped panels; no panic when a session ends). Engine:
  `panel.show_files`, `terminal.show`, `panel.toggle_terminal` starts the shell itself, and
  `terminal.open` shows the new terminal in its panel; MCP tools `show_files` and `terminal_show`.
- **Sessions and login scripts in the window** (RC-050-03, RC-050-04, RC-050-08; integration of
  wave 010-w3). The connection manager opens the login-script editor ("Login scripts..."), a
  layer over the manager; an SSH connection's form shows its session (none, connecting,
  connected with its channels) with Connect or Disconnect, and Test runs `connections.test` for
  every kind. Ctrl+Shift+F in the file list closes the active panel's connection;
  `connections.disconnect` also drops the session an FTP connection keeps for its panels.
- **SFTP file system and panel** (RC-060-02). `rc_remote::SftpVfs` implements `Vfs` on
  russh-sftp 3 over two channels of a connection's pooled SSH session (names and file streams),
  passes the conformance suite against the testkit server's new `sftp` subsystem, and treats the
  server as hostile: names with `/`, `\`, NUL, CR, LF or `.`/`..` are dropped, a listing is
  capped in entries (500 000) and time, every request has a timeout (`sftp_timeout`), a closed
  channel is `connection_lost`. Links are resolved a few at a time; reads stream, seek and start
  at an offset (for RC-060-07). `BackendId::Sftp { connection_id }`; the engine opens it for
  `sftp://<connection>/<path>` (`<connection>` alone: start or home directory), keeps it, registers
  it with the operations queue and replaces it after a lost session. An SSH server in the drive
  bar opens in its home directory; the path bar reads `sftp://<name>/...`, `panel.navigate` takes
  written locations, and panels on a server show a rights column. MCP `list_dir`, `files_stat`
  and `navigate` take `sftp://` paths; new codes `sftp_unavailable`, `sftp_timeout`,
  `sftp_protocol`, `sftp_listing_too_large`, `sftp_connection_not_found`,
  `sftp_connection_ambiguous`. Ctrl+N opens the quick connection: host, port, user, password or
  key file, optionally saved as a connection (secrets into the vault, the master password asked
  only then); unsaved, it lives in memory for the run (`connections.quick_connect`, GUI only)
  until `connections.disconnect` closes it and drops its secrets; MCP never reaches one by id.
  The drive bar lists every server of the connection tree; a folder is a button that opens the
  drive menu at its servers (`Drive::folder`).
- **SSH terminal with login scripts** (RC-060-03). A panel's terminal runs a shell on an SSH
  server: `rc-term` drives a channel of the connection's pooled session (one TCP connection with
  its SFTP panel) with a PTY (`xterm-256color`, the widget's size, `window-change` on a resize)
  and ends with the channel or the connection, the exit status in the status line. The
  connection's login script runs on the shell first - its secrets read from the vault before
  anything reaches the server, typed input held until it ends (Ctrl+C stops it), its progress in
  the status line - and a run that times out or fails says so in the terminal and leaves the
  shell usable. A start folder (the SFTP panel's, `cwd`, else the connection's start directory)
  is a POSIX-quoted `cd` after the script. Command `terminal.open_ssh` (an SFTP panel's terminal
  toggle opens it); MCP `terminal_open` takes `connection_id` (exec, code bound to the
  connection), `terminal_list` shows the run, an echoed password leaves `terminal_read_screen`
  masked, and a locked vault answers `vault_locked` without a dialog.
- **Remote command** (RC-060-04). `ssh.exec` runs one command on a connection's pooled SSH
  session in an `exec` channel without PTY or login script (`rc_remote::ssh::exec_command`):
  stdout and stderr apart, each capped (1 MiB by default, at most 4 MiB, `*_truncated`), the
  exit code or signal, a time limit (60 s by default, at most 3600 s; `timed_out` keeps what came
  so far), optional text on stdin. A run that ends early or is dropped sends `TERM` and closes
  its channel; the session stays. The command goes to the server unchanged and is logged only
  masked (`exec_invalid` for an empty or overlong one or a NUL). MCP tool `ssh_exec` (class
  `exec`): asked in the window with the connection and the full command, headless a
  confirmation code bound to connection, command and input; output masked, the vault's secrets
  included. A "Run command" dialog in the window, opened for a connection.
- **FTPS certificate trust** (RC-070-02). A certificate the system does not trust (self-signed,
  unknown CA, wrong name) opens a dialog with its SHA-256 fingerprint, subject, issuer, validity
  and the reason - accept once, trust and save, cancel - instead of only failing; "trust and save"
  pins it per host and port (`tls_certificates`, migration 0013). A certificate other than the
  pinned one stops the connection with `certificate_changed`, even a validly signed one, until
  the pinned one is removed (`certificates.remove`); a pinned certificate past its validity warns
  (`certificate_expired`, accept once only). The trust hook now decides after the system roots
  on every handshake; no password is sent before it passes. `certificates.answer` and
  `certificates.remove` are GUI only; MCP tool `certificates_list`.
- **Servers in the window** (RC-050-04, RC-060-02, RC-060-03, RC-060-04, RC-070-02; integration
  of wave 4). In the connection manager Enter or "Open in panel" shows an SSH connection in the
  active panel, "Terminal" starts `terminal.open_ssh` there and "Run command..." opens the
  command dialog; an FTPS connection's form lists the certificate trusted for its server with
  "Forget". A command line on an SFTP panel opens the command dialog with the line (`cd` still
  moves the panel), and Ctrl+Shift+F also disconnects an SFTP panel's server. The drive bar
  shows marked servers and quick connections as buttons of their own and each top-level folder
  of the tree as a button that opens the menu at all its servers (`drives.list` lists every
  server with `Drive::favourite`). `rc-db` refuses control characters in a connection's name,
  user and start directory (`control_character`), and an MCP call reaches no quick
  connection's session or open backend (`connection_not_found`).

- **Login scripts** (RC-050-08). A login script types after an SSH login what a person would:
  wait for a prompt (a size-limited regular expression on the output, colour codes removed),
  send text, send a stored secret, send Enter, pause. `rc-remote` plays it against any async
  byte stream with per-step and overall timeouts and cancellation, and reads every secret before
  it sends anything (`vault_locked` sends nothing); templates for `sudo -i`, `su - root` and a
  second password, and a test run against sample output. Scripts live in `rcommander.db`
  (migration 0009, `login_scripts` and the encrypted `login_script_secrets`, re-encrypted with a
  new master password); a connection names the one it runs. Engine commands `login_scripts.*`;
  MCP tools `login_scripts_list`, `_get`, `_create`, `_update`, `_delete` (confirmation code) and
  `_assign`; a create or update with steps and an assign are exec. A `send_secret` step, the
  steps before it, assigning a script with one and storing a script's secret are the window's
  only. The editor module is written;
  the run on an SSH terminal follows with RC-060-03.
- **SSH sessions** (RC-060-01). `rc_remote::ssh::SshSession` connects on russh with timeouts
  for TCP, handshake and login and a cancel token, checks the server key through the trust store
  before any secret is read, and logs in in a per-connection order (default agent/Pageant, the key
  from the vault with its passphrase, the password from the vault; `keyboard-interactive` when the
  server only asks by prompt), logging the method but never a secret. `rc-engine` pools one
  session per connection (every channel shares its TCP connection, keepalive 30 s, idle close,
  `connection_lost` and a reconnect on next use); `connections.connect`, `.disconnect`, `.test`,
  `.session_prefs` and `.set_session_prefs` with their MCP tools, the sessions in
  `connections_list`. Over MCP a locked vault answers `vault_locked` without an unlock dialog.
  Session settings in migration 0010; an in-process russh test server (`testkit`).
- **FTP/FTPS connections** (RC-070-01). The connection tree takes the kinds `ftp`, `ftps`
  (explicit) and `ftps_implicit` (port 990) and the auth method `anonymous`; every write checks
  that the kind can log in with the method (`auth_unsupported`), that an FTP password login
  names a user (`username_empty`) and that FTP opens as files (`view_unsupported`). The password
  is the connection's vault secret. `ftp://<connection name>/<path>` reaches a connection from
  `panel.list_dir` and the new `files.stat` (`BackendId::Ftp`): the session is opened on first use
  with the stored password (`vault_locked`, `password_not_stored`) and dropped when the connection
  or its secret changes. `Engine::test_ftp_connection` logs in once (the FTP part of
  `connections.test`, RC-060-01); MCP tool `files_stat`, FTP kinds in the `connections_*` tools. suppaftp's
  `trace` lines, which carry `PASS`, never reach the console log. Each FTP connection keeps its
  data mode (passive, active) and name encoding (Latin-1, UTF-8) (migration 0012). Active mode
  listens only on the control connection's address and takes exactly one connection, from the
  server. Fixed on the way: an FTPS upload to a server that sends TLS 1.3 session tickets lost
  its tail (data connections now close with `close_notify` and are drained first); listings are
  capped at 64 MiB and listed names with `/`, `\`, NUL, CR, LF, `.` or `..` are refused; a data
  connection that stalls for the timeout fails.
- **Host-key dialogs** (RC-050-07). An unknown SSH host key opens a dialog over the window with
  server, key type, `SHA256:` fingerprint and randomart: "Connect once", "Trust and save",
  "Cancel". A changed key opens a red warning with the stored and the presented fingerprint and
  only "Replace stored key..." and "Cancel"; replacing is a second step of its own. The keyboard
  starts on Cancel (Back), Escape cancels; the answers go through the GUI-only
  `hostkeys.answer` and `hostkeys.replace`, and the result shows in the status bar.
- **MCP question in the window** (RC-010-13). A tool the MCP policy asks about now waits for the
  person: the window comes to the front and shows the tool, its kind, its masked arguments and
  the panel it acts on; Allow, Allow for this session (write tools only) or Deny (Escape), and no
  answer within two minutes is a no (`denied_by_user`, `timed_out`). The answer is the `gui_only`
  command `mcp.answer` (`Engine::ask_mcp`, `EngineEvent::McpQuestion`), so no tool can give it,
  and a confirmation code counts for nothing while the window runs; the status bar counts the
  questions waiting. Headless, an `ask` call is refused (`headless_ask_denied`) unless the new
  protected setting `mcp.ask.headless_code` allows the confirmation code.
- **File icons** (RC-010-10). Every row of the file list shows an icon before its name: on
  Windows the one Explorer shows (`SHGetFileInfoW` by extension without touching the file, per
  file for `.exe`, `.lnk`, `.ico`, `.url` and folders with their own icon, at the display's
  scaling), loaded on a thread of its own for the rows on screen only and kept in a bounded LRU
  cache; generic file and folder icons, drawn in code, stand in until then, on Linux and macOS,
  and inside archives and on servers (by extension only). The setting `appearance.file_icons`
  (Native, Generic, Off; MCP through `settings_get` and `settings_set`) chooses.
- **Tabs, folder history and hotlist** (RC-010-03). Folder tabs per panel as in Total Commander:
  Ctrl+T opens the panel's folder in a new tab, Ctrl+Up the folder under the cursor, Ctrl+Shift+Up
  in the other panel; Ctrl+W closes (the last tab stays), Ctrl+Tab and Ctrl+Shift+Tab step round;
  a click shows a tab, a middle click closes it, a right click locks, copies or closes it. A
  locked tab (`*` before its title) opens a new folder in a new tab. Each tab keeps its folder,
  sort, view and cursor and a history of 50 folders (Alt+Left, Alt+Right, Alt+Down for the list).
  Ctrl+U swaps the panels' folders, Ctrl+Shift+U their tab rows; Ctrl+Left and Ctrl+Right show
  the folder under the cursor in the left or right panel. The directory hotlist (Ctrl+D) adds the
  current folder and opens entries, with hotlist folders and an optional folder for the other
  panel, edited in its own dialog. Tabs are stored when the window closes and come back at the
  start; a vanished folder opens its nearest parent and the status bar says so. Migration 0008
  (`tabs`, `dir_history` as a retained table, `hotlist`); commands `tabs.*`, `history.*`,
  `hotlist.*`, `panel.swap`, `panel.transfer`, each with its MCP tool except `tabs.next`.
- **File operations on the function keys** (RC-010-07). F5 copies and F6 moves from the active
  panel into the other one through a dialog with an editable target (relative to the source
  folder; a folder to copy into, or for one entry its new name), a preset for existing targets
  and verify after copying; OK runs in a compact progress window (pause, cancel, to the
  background), "In the background" in a collapsible bar where a second job starts beside it.
  Shift+F5 copies beside the file under a new name, Shift+F6 renames in the list, F7 makes
  nested folders with the cursor on the new one, F8/Delete ask before the recycle bin and
  Shift+F8/Shift+Delete warn before deleting for good, Shift+F4 makes a text file and opens it
  in the editor; Shift+F6 changes only the case of a name too. Conflicts show both files and every answer of the queue (also "rename to" with
  an editable proposal), a failing file offers retry, skip, skip all and cancel; afterwards both
  panels are read again and copied files deselected. F4 opens the editor of the new Programs page
  in the settings (default Notepad); F3 an external viewer only when one is set there, else
  rCommander's own viewer (both settings protected). The
  function-key bar follows Shift, Ctrl and Alt, runs a key on a click and can be hidden. Engine:
  `ops.dialog`, `ops.copy_to`, `ops.move_to`, `file.open_external` (all omitted from MCP), and
  `rc-ops` copies or moves one entry to a path of its own (`CopyAs`, `MoveAs`).
- **Quick search, quick filter and command line** (RC-010-08). Ctrl+Alt with letters jumps to
  the first name that starts with them (setting `quick_search.keys`: Alt with letters, or letters
  alone; `quick_search.anywhere`, `quick_search.case_sensitive`; `*` and `?` as wildcards),
  ArrowDown and ArrowUp step between the matches. Ctrl+S filters the panel as typed
  (`panel.filter`, MCP tool `panel_filter`): the filter shows in the path bar, stays after Enter,
  goes with the folder or with Escape, and deselects what it hides; Ctrl+Shift+S applies the last
  one again. Letters alone go into the command line under the panels: Enter runs it in the
  active panel's folder (`cmdline.run`, class `exec`, no MCP tool) - `cd`, `chdir`, `cd..`,
  `cd /d` and a drive (`d:`) move the panel without a process, any other line opens a console
  window (`cmd /s /c`, Shift+Enter `/k`; `sh -c` elsewhere); Ctrl+Enter, Ctrl+Shift+Enter and
  Ctrl+P add the name, the full path and the folder, quoted. The last 30 lines are kept in the
  database (bounded, out of MCP's reach), ArrowUp and ArrowDown in the field and Alt+F8 bring
  them back. A line is checked first (no control characters, at most 8000 characters) and never
  repeated in an error; outside a local folder the line is disabled.
- **Branch view and the find-files dialog** (RC-020-03). Ctrl+B shows every file below the
  panel's folder flat, each named by its path relative to it (`sub\file.txt`), folders left out;
  Ctrl+Shift+B only the selected folders and files; Ctrl+B again leaves into the folder of the
  entry under the cursor. The list fills in the background, follows the panel's sort and hidden
  switch, stops at 100 000 files, ends when the panel moves on, and a refresh reads it again;
  copy, move, delete and open act on the real files. Alt+F7 opens the find-files dialog (General
  and Advanced tabs as in Total Commander, hits as they are found, Stop, Go to file, F3/F4 at the
  hit); "Feed to listbox" shows the hits flat in the panel the same way. Commands
  `panel.branch_view`, `panel.feed_paths` and `files.find_dialog`; MCP tools `panel_branch_view`
  and `panel_feed_paths` (read). The searched masks are kept (`search.history`).
- **Viewer window and Quick View** (RC-020-07, window part). F3 (`view.open`) opens Lister over
  the window on the file under the cursor: text, binary (80 columns), hex (rows as `xxd`) and
  image, switched with 1 to 4; A, 6 and 8 choose Windows-1252, UTF-16 LE and UTF-8 as Lister
  does, E steps through all five encodings, W wraps, T changes the tab width, F2 reads the file
  again, N and P step to the next and previous file of the panel. A page at a time is read
  through `rc_engine::viewer` off the UI thread; the scrollbar works by byte position. Text is
  selected with the mouse and copied with Ctrl+C. F7 or Ctrl+F searches text (with or without
  case) or hex bytes, forward or backward, over the whole file with progress in the status line
  (Escape stops it); F3 and Shift+F3 search on, Ctrl+G goes to an offset. Images (PNG, JPEG,
  GIF, WebP, BMP, ICO) decode on a blocking thread within limits (256 MiB file, 64 Mi pixels,
  32768 per side) and show fit or zoomed (Num+/Num-, F) and turned (R, Shift+R); a damaged one
  says so. Ctrl+Q (`panel.toggle_quick_view`) shows the entry under the cursor in the other
  panel and follows the cursor - a file as in Lister, a folder as its counts and the bytes of its
  files. Both commands are omitted from MCP (purely visual). New dependency: `image` (decoders
  for these six formats only) and iced's `image-without-codecs`.
- **Unpacking archives** (RC-030-03). Alt+F9 (also Alt+F6) unpacks the selected zip, 7z and tar
  archives in a dialog (target, file mask, a folder per archive, with or without paths, conflict
  preset) as an `rc-ops` job (`archive.extract`). Entries whose names would leave the target (zip
  slip, absolute, drive, UNC, names Windows cannot hold) and stored links are skipped and listed;
  a link already in the target is never written through; set-user-id bits are dropped. Encrypted
  zip (ZipCrypto, AES) and 7z ask for their password (`archive.password`, GUI only; a wrong one is
  `password_wrong`), which lives for the job only. A cancel removes the file being written. F6 out
  of an archive is refused. MCP: `archives_extract` (overwriting needs a confirmation code;
  encrypted entries report `password_required`).
- **Packing archives** (RC-030-04). Alt+F5 packs into zip, 7z (solid or not), tar, tar.gz, tar.xz,
  tar.bz2 or tar.zst (pure-Rust ruzstd: level 0 stores, 1 to 9 is its fastest level) at levels 0
  to 9, Alt+Shift+F5 with "delete the packed files" preselected (`archive.pack`). Options: subfolders,
  paths, one archive per entry, links stored or followed. The archive is written under a temporary
  name and renamed when complete, so a cancel leaves nothing under the target's name; a panic in an
  archive crate fails that archive with `pack_failed` instead of ending the app; the sources
  are deleted only after a complete archive. MCP: `archives_pack` (overwrite and delete sources need
  a confirmation code; a source that is or holds keys or credentials is refused).
- **Panel and terminal in the same folder** (RC-040-04). Turning a panel to its terminal, or
  moving the panel while it shows the terminal, sends the shell to the panel's folder; turning
  back to the files shows the folder the shell was last in (settings `terminal.follow_panel` and
  `terminal.panel_follows`, both on). The `cd` is typed only while the shell waits at an empty
  prompt (OSC 133), never into a running program or a half-typed line; otherwise it waits for the
  next prompt and the panel's status line says why. The shell reports its folder with OSC 7 or
  OSC 9;9 (Windows, WSL share and drive paths, Unix); folder names are quoted for PowerShell,
  POSIX shells and cmd so that nothing in a name runs. New shells get the integration at their
  start (`terminal.shell_integration`, on): PowerShell through `-EncodedCommand`, bash through
  `PROMPT_COMMAND` (also in WSL via `WSLENV`), zsh through `ZDOTDIR`, cmd through `PROMPT`.
  New command `panel.open_terminal_here` (a shell in a panel's folder, in that or the other
  panel); `panel.get_state` reports a terminal panel's shell folder, prompt and follow status.
- **Properties, attributes, links and occupied space** (RC-020-06). Alt+Enter shows the
  properties of the entry under the cursor or of the selection (kind and link target, size and
  size on disk, created, modified and accessed, owner and mode on Unix, comment; sums for
  several) with Total Commander's "Change attributes" in the same dialog: read-only, hidden,
  system, archive, the Unix mode and both times, optionally down the folders for files, folders
  or both. Ctrl+Shift+F5 creates a `.lnk` shortcut (Windows, `IShellLinkW`), a symbolic link, a
  hard link or a junction; kinds the file system cannot make are greyed out, and a symbolic link
  without Developer Mode says so and points to the junction. Space counts the folder under the
  cursor into the size column, Alt+Shift+Enter all of them, in the background (Escape stops),
  Ctrl+L shows the occupied space of the selection; hard links count once. Ctrl+Z edits the
  comment in the folder's `descript.ion` (Total Commander's format), Ctrl+Shift+C copies the full
  paths of the selection. `Vfs` gains defaulted `property_capabilities`, `details`,
  `list_details`, `set_properties` and `create_link`; `rc-ops` counts space and applies
  attributes down a tree. Commands `file.properties`, `file.set_attributes`, `file.create_link`,
  `file.dir_size`, `file.set_comment`, `clipboard.copy_names`, `panel.select_and_size`,
  `panel.count_dir_content`, `panel.cancel_dir_sizes`; MCP tools `files_properties`, `files_dir_size`
  (read), `files_set_attributes`, `files_create_link`, `files_set_comment` (write; attribute
  changes and links refuse sensitive paths).
- **Connection manager** (RC-050-04, with the dialog of RC-050-06). Ctrl+F (`connections.manager`)
  or the status bar opens a dialog with the connection tree (filter by name or host; arrows,
  Enter, F2 rename, F7 new folder, F8/Delete delete after a question, Insert new connection,
  Ctrl+X/Ctrl+V and dragging move) and the form of a connection (protocol, host, port, user,
  login method, key file, password and passphrase, login script, view, start folder, notes;
  errors at the field). Secrets are typed only and never shown back; the master password is set
  or asked only when a secret is about to be stored. `connections.set_favourite` (MCP
  `connections_set_favourite`) chooses the drive bar's servers, by default the root level. The
  ssh_config import is a page of the dialog: preview, choice per host, target folder, key files
  into the vault only on request. Ctrl+Shift+F stays reserved for disconnecting (RC-060-01).
- **Shell context menu** (RC-080-02). A right click on a file, Shift+F10 or the context-menu key
  opens the Explorer's context menu for the selection in a local folder under Windows, with every
  shell extension, "Send to" and "Open with" filled (`IContextMenu2/3`) and rCommander's copy,
  rename and properties on top; a right click beside the rows or on `..` opens the folder's menu
  ("New", "Paste"). On servers, in archives, on Linux and macOS, and where the shell has no menu
  for a path, rCommander draws its own menu of the commands whose keys are bound. The selection
  works as in the Explorer: a right click outside it takes only the clicked entry. New command
  `panel.context_menu` (MCP: omitted, the menu is the window's).
- **Copy name and full path from the context menu** (follow-up of wave 5, RC-080-02,
  RC-020-06). The context menu of entries - above the Explorer's entries and in rCommander's own
  menu - has "Copy name" and "Copy full path", one line per selected entry. Full paths, also
  those of Ctrl+Shift+C, are the ones the panel shows: inside an archive the archive's path with
  the path inside, on an FTP or SFTP connection `ftp://` or `sftp://<name>/<path>`.
- **Offer to remove an unused vault** (follow-up of wave 5, RC-050-03). When the last stored
  password or key is deleted, the window asks whether the master password should go too:
  Remove runs `vault.remove`, Keep or Escape leaves the vault.
- **Multi-rename dialog** (RC-020-02). Ctrl+M (`multi_rename.open_dialog`) opens Total
  Commander's multi-rename tool on the selection: name and extension masks with placeholder
  buttons and a menu of the others, search and replace (`^`, `1x`, `[E]`, RegEx, Subst.), case,
  counter, a virtualised preview table with each conflict and its reason (Start is blocked while
  there is one), the order of the files changeable for the counter, presets with `<Default>`
  and "Last used", an optional log of the pairs carried out, Undo; usable without a mouse. The
  preview is debounced and made off the UI thread, the last input winning. A `\` in a new name
  moves the entry into a subfolder, created when missing, never out of the folder (`..`, roots,
  drives, shares and empty parts are conflicts). Presets are settings values with commands
  `multi_rename.preset_list|save|delete|rename` and their MCP tools.
- **Import from Total Commander** (RC-050-09). A page of the connection manager reads
  `wincmd.ini` (`%APPDATA%\GHISLER`, Total Commander's registry key, or a typed path) and
  `wcx_ftp.ini` (where `wincmd.ini` names it or beside it): the directory hotlist with its
  submenus, the folder tabs of both panels (locked ones stay locked, missing folders only on
  request, appended or replacing) and the FTP, FTPS and SFTP connections with their folders, all
  into folders named "Imported from Total Commander"; a preview with a box per row first, a second
  import adds nothing twice. Programs, internal commands, server and plugin paths of the hotlist
  are skipped with their reason. Its own INI reader takes UTF-16, UTF-8 and ANSI, at most 1 MiB
  per file, and never runs anything. Obfuscated FTP passwords are read only when "Take the
  passwords" is ticked, then decoded in zeroized memory straight into the vault; one behind Total
  Commander's master password is never read. Commands `import.total_commander` (MCP tool
  `import_total_commander`: a read for the preview, a write for the import, never a password) and
  `import.total_commander_passwords` (GUI only).
- **Drag and drop, files on the clipboard** (RC-080-01). Entries dragged from one panel onto the
  other open the copy dialog (with Shift the move dialog) for them, as in Total Commander; dragged
  out of the window under Windows they go to the Explorer, a mail or a browser upload through the
  shell's own data object and drag loop (`SHDoDragDrop`, drag image included). Files the Explorer
  drops onto a panel are copied into its folder (moved with Shift) by the operations queue, with
  progress and conflict questions; Ctrl+C and Ctrl+X put the panel's files on the clipboard as
  the Explorer does (`CF_HDROP`, "Preferred DropEffect"), Ctrl+V copies (after a cut: moves) the
  Explorer's files into the panel. Remote and archive entries are fetched into a temporary folder
  of the session first (a question above 256 MiB), which is removed when rCommander closes.
  Dropped and pasted paths are taken only as plain absolute paths without `.` or `..` parts, at
  most 10,000. No new engine command (MCP copies with `ops_copy`); Ctrl+C, Ctrl+X and Ctrl+V are
  `"window"` rows of the keymap.
- **Command palette and keyboard reference** (RC-080-05). Ctrl+Shift+P opens a palette that finds
  every action by its name or key and runs it as the key would, plus the commands without a key
  that need no parameters and the settings and database dialogs. The keys the window handles
  itself (Ctrl+Enter, Ctrl+Shift+Enter, Ctrl+P, Alt+F8, Ctrl+Shift+F, Ctrl+Shift+P, and Ctrl+C,
  Ctrl+X, Ctrl+V for files on the clipboard) are
  `"window"` rows of the keymap instead of stale reservations; every row has a name
  (`keys.<name>` in `en.json`). Every command without a key has a row in
  `app/palette/reach.json` saying how the keyboard reaches it or why not, and a test fails for a
  command with neither; `keymap/tc.json` lists rCommander's own keys, its deviations from Total
  Commander and the TC keys left free. `scripts/keyboard-reference.sh` generates the wiki page
  `reference/keyboard-shortcuts.md` from this data, its `--check` runs in the preflight;
  `docs/accessibility.md` states what iced 0.14 offers (no screen-reader support). The palette
  is a window key, not a registry command, so MCP has nothing new.
- **Diff window and synchronize-dirs dialog** (RC-020-04, GUI and queue part). Ctrl+Shift+F3
  (`compare.open_diff`) shows two files side by side in one windowed list (only the rows on screen
  are drawn), changed, deleted and inserted lines tinted, Alt+Down/Alt+Up to the next and
  previous difference, ignore white space, case and line endings; binary and large files show
  both sizes and the first differing byte. Alt+Shift+F2 (`sync.open_dialog`) compares the
  panels' folders in the background (Stop/Escape cancel), lists the rows with filters
  (differences, all, equal, left only, right only) and an action per row to click through, and
  asks before running: copies each way, deletes that can be unticked, permanent delete, ask
  before replacing. The plan runs as `rc-ops` copy, mkdir and delete jobs with the file
  operations' progress window and questions (`SyncPlan::jobs`, `Engine::sync_jobs`). New command
  `sync.apply`, MCP tool `dirs_sync_apply`: compares again, starts from the proposal or from
  nothing, sets actions by row path; `allow_deletes` or `overwrite` make the call destructive
  (confirmation code), without them nothing is deleted and existing targets are skipped; copies
  of keys and credential files are refused. New error code `sync_row_not_found`. Shift+F2
  (`compare.select_differences`, MCP `panel_select_differences`) selects in both panels the files
  the other side lacks, has older, or has in another size (by content: equal bytes are equal
  whatever their times); the conflict dialog of the file
  operations gains "Compare", which opens the diff window over the question.
- **Queue window like Total Commander** (RC-010-14). Each target backend of the queue keeps its
  waiting jobs in an order that can be changed: up, down, to the front; a free lane starts the
  first waiting job that is not paused. The queue window (Ctrl+Shift+Q - in Total Commander the
  Quick View window, which rCommander does not plan - or "Queue" on the background bar) lists every job with kind, source and target, lane, state and progress; it
  moves and removes waiting jobs, pauses and resumes one job or all, cancels a running one after
  a yes, clears the finished ones, and brings up a job's question. F2 in the F5/F6 dialog queues
  the job. New registry group `queue.*` (`list`, `move`, `remove`, `pause_all`, `resume_all`,
  `clear_finished`, `window`) with MCP tools `queue_list`, `queue_move`, `queue_remove`,
  `queue_pause_all`, `queue_resume_all`, `queue_clear_finished`; new error code
  `job_not_waiting`.
- **Transfers local ↔ SFTP** (RC-060-05). F5/F6 between a local and an SFTP panel copy and move
  in both directions through `rc-ops`: on a server a file is written as `<name>.rcpart` and
  renamed when complete, so a cancel or a lost connection never leaves a half file under the
  target's name, and an overwritten file stays until the new one is there; a move checks each
  copy's size on the target before it removes the source. A download waits in the server's lane:
  two jobs per connection run at once, four in all, the rest wait in the queue (settings
  `transfers.per_connection`, `transfers.max_running`, and `transfers.buffer_kib`, default 256
  KiB, on a new "Transfers" page). The F5/F6 dialog gains "Keep time stamps and permissions"
  (`JobOptions::keep_attributes`, on: the modification time, the Unix mode only between Unix
  sides); SFTP keeps 64 writes of 32 KiB in flight per file. `ops.copy`, `ops.move`,
  `ops.copy_to`, `ops.move_to` and the MCP tools `ops_copy`/`ops_move` take
  `sftp://<connection>/<path>` sources and targets (MCP: `keep_attributes`).
- **FTP in panels** (RC-070-03, without resume). An FTP or FTPS server opens in a panel like an
  SSH server: from the drive bar, Enter or "Open in panel" in the connection manager, and
  `ftp://<connection>/<path>` (also `ftps://`) in the path prompt; it starts in the connection's
  start directory or where the login starts (`PWD`), the path bar writes `ftp://<name>/`, the
  rights column shows when the server lists rights, Ctrl+Shift+F disconnects. The session is
  registered with the operations queue, so F3, F5 and F6 reach it: local and SFTP to and from FTP
  through the generic copy. `rc_remote::ftp` pools the connections per server: listings and
  commands share one control connection, transfers run on up to `FtpConfig::transfers` more
  (default 2) and one past the limit waits; idle connections get a `NOOP` every 30 s and close
  after 5 minutes unused. Listed names with a control character or a drive prefix (`C:x`) are
  dropped, so no download leaves its folder; SFTP listings judge names by the same rule
  (`rc_remote::listed_name`). The FTP test server joins rc-remote's `testkit`. `ops.copy` and
  `ops.move` open an `ftp://` target or source for the queue as they do an `sftp://` one, and an
  `sftp://<user@host>` location names a quick connection when no saved connection has that name
  (F5 into a quick connection's panel).
- **Network drives** (RC-010-16). `drives.map_network` maps a share `\\server\share[\...]` to a
  free drive letter through `WNetAddConnection2W` with `CONNECT_INTERACTIVE | CONNECT_PROMPT`
  (Windows asks for the credentials and keeps them; `CONNECT_UPDATE_PROFILE` for "Reconnect at
  sign-in"), `drives.unmap_network` disconnects one through `WNetCancelConnection2W`, forced only
  on request when files are open (`network_drive_in_use`). Folder and letter are checked before
  Windows sees them, Win32 answers become stable codes, the blocking calls run on the blocking
  pool (`rc-engine/src/drives/wnet.rs`, `windows-sys`, `unsafe` in that module only; elsewhere
  `network_drives_unsupported`). `drives.list` names a network drive's folder (`remote`). The
  window offers both under the drive menu's drives (Alt+F1, Alt+F2), in a drive's new context menu
  (right click on a drive button or menu row) and in the command palette, with no key of their
  own; a network drive's button names its folder. Mapping is GUI only; MCP disconnects with
  `drives_unmap_network`, destructive, its confirmation code bound to the drive and to `force`.
- **Resume of interrupted transfers** (RC-060-07). A copy or move with an SFTP or FTP/FTPS
  server on either side writes `<name>.rcpart` (downloads now on the local disk too) and keeps it
  when the connection breaks: the file is retried after 5, 10, 20 s on a reopened session and
  continues where the part ends (`Vfs::open_read_at`, `REST`, `APPE`), only while the source
  keeps its size and time and the part's last 64 KiB match - otherwise, and on a server without
  `REST`, it starts over. Spent retries pause the job as interrupted for Resume (settings
  `transfers.retry_count`, `transfers.retry_delay_secs`). The conflict dialog offers "Resume" for
  a part an earlier copy left (MCP `on_conflict: resume`). Such jobs are kept in `rcommander.db`
  (migration 0014, `transfer_jobs`, retained) and come back paused after a restart; `ops_list`
  shows them `resumable`, `ops_resume` continues, `ops_cancel` discards with the part.
- **Transfers between two servers** (RC-060-06). F5/F6 between two server panels - SFTP and
  FTP/FTPS in any pairing, two servers or the same one - stream the file from one to the other
  through rCommander, with no local file: the queue now reads and writes every copy at once
  through four buffers of its buffer size, so a slow target stops the source from reading on
  and memory stays at those buffers. Within one SFTP server the copy uses the panel's one
  connection; copies within one FTP server open their streams one at a time, so two of them
  never wait on each other's transfer connections. A failing target ends both streams at once
  and is named in the job's failure (`target`); resume, conflicts, pause and cancel work as for
  local transfers.
- **Design guidelines** (RC-080-08, stage 1). `docs/design.md` is the binding source for UI
  work (named in `AGENTS.md`): colour tokens, type, spacing, the small, medium and large dialog
  sizes, one button row at the bottom right in Windows order, text that never leaves its
  container, focus and selection states, tables, keyboard help lines, and the list of dialogs
  that still deviate. New theme building blocks: `theme::ellipsis::middle_ellipsis` (paths and
  names shortened in the middle by estimated font width, never inside a character) and
  `theme::layout` (`dialog_card` in the small and medium sizes, `button_row`, `primary_button`,
  `secondary_button`); the dialogs move onto them in stage 2.
- **Security review before the beta** (RC-080-03). Threat models `docs/security/vault.md`,
  `mcp.md` and `remote.md` (assets, actors, trust boundaries, each threat with its countermeasure
  and test, residual risks, findings). New rc-mcp tests over the whole tool list: every
  destructive and exec tool and every escalating call is refused headless, asks with codes, and
  a code answers its own call once (`tool_gate`); no tool unlocks the vault or trusts a host key
  or certificate, and an unknown host sees no login (`no_unlock_or_trust`); a canary sweep calls
  every tool unlocked and locked after real logins and finds no secret in answers, events, logs
  or data files, and planted leaks prove each check fails (`secret_canary_sweep`). A headless
  confirmation code is now bound to every argument of its call, not only to the terminal,
  connection or command it names; a call with more arguments than the question can show is
  refused; FileZilla's and WinSCP's password stores are sensitive paths; a stored vault row may
  name at most 1 GiB and 16 passes and must be version 1; an rc-db test holds every
  `_enc` column against `SECRET_COLUMNS`. `deny.toml`: every ignored advisory carries its reason,
  wildcard versions are denied.
- **About page and app icon** (RC-010-19). The settings' last page, About, shows the owner's
  logo (light or dark), version, commit, build time, platform, the addresses (marked "not yet
  published" while the repository is private), author and licence, with "Copy version info" for
  bug reports; its Licences tab lists every crate the binary links with its licence, a filter
  and a count per licence. The command palette opens it ("About rCommander"); MCP reads the same
  facts with `app.about` (`app_about`). The list is generated by `scripts/licenses.sh` from
  `cargo metadata` and `cargo tree` and held to `Cargo.lock` by tests. The exe, the window,
  Alt+Tab and the taskbar show the owner's icon (`docs/assets/`). The window title is fixed as
  Total Commander's, `rCommander <version> - © <author>`, instead of the active path; name,
  version and author come from `rc_engine::about`, the version only from the workspace manifest.
- **Fonts per area** (RC-010-17). Settings, Appearance chooses a font and a size (8 to 24) for
  the file lists (both panels, their tabs, the path line), the terminal and the viewer, from the
  families installed (iced's font database, no new dependency), with a "Monospaced fonts only"
  filter and a sample line; a change takes effect at once. A family no longer installed draws in
  the area's default. A list row's height and the fixed columns' widths follow the size, the
  paging counts rows of that height, the middle ellipsis measures in a monospaced font's
  advance. Six unprotected settings (`appearance.list_font[_size]`, `terminal.font[_size]`,
  `viewer.font[_size]`, type `font` or `int`) that `settings_get` and `settings_set` reach; at
  most 64 chosen names are kept for the program's life.
- **Browse... beside path fields** (RC-010-18). Every field that takes a local file or folder
  has "Browse...", which opens Windows' own open, save or folder dialog with the field's file
  types and its folder: the private key file of the connection manager and the quick
  connection, the database backup and restore file, the start folders, viewer and editor of the
  settings, the ssh_config and Total Commander files of the imports, the multi-rename log and
  the target folder of split and combine. The dialog runs on a thread of its own with the window
  as owner, so the window keeps drawing; the path chosen goes into the field as typed text, and
  Cancel changes nothing. Window only - no command, no MCP tool; hidden on Linux and macOS.
- **Folders in the selection** (RC-020-08). The setting `selection.include_folders` (Folders
  page, off by default, unprotected, so `settings_set` reaches it) lets Num+ and Num- select and
  deselect folders by a mask without a directory part too (`*.*` every folder; exclusions count
  for folders; `*\` works as before), and Shift+F2 also select the folders only one side has
  (`rc_engine::sync` gives such a folder a row without listing it). Alt+Num+/Alt+Num- stay with
  files. The MCP descriptions of `panel_select_by_mask`, `panel_deselect_by_mask` and
  `panel_select_differences` name the setting.
- **Terminal over the whole window width** (RC-040-05). `terminal.maximize`, Ctrl+Ä (Ctrl+' on
  a US layout, the same key `VK_OEM_7`), lays the active panel's terminal over the area of both
  panels and back; a panel showing its files turns to its terminal first (a shell starts when
  none fits, as Ctrl+Ö). The other panel is hidden, not closed; the drive bars, the folder tabs,
  the command line, the function-key bar and the status bar stay. The session runs on and its
  grid and PTY follow the new width. Both panels come back with the same key, when the panel
  turns to its files or its last terminal closes, and when the other panel becomes active. Kept
  from the shell like Ctrl+Ö; not stored, a start shows two panels. MCP: `omitted` (the
  window's layout only).
- **Icons on the dialogs' buttons** (RC-080-07). Save, Close/Cancel, New, New folder, Browse,
  Delete, Rename, Connect, Disconnect, Terminal, Test, Import, Copy, Move, Pause/Resume, Queue,
  Search, Stop and OK carry a Fluent icon before the label, in the button's text colour (light,
  dark, dimmed when disabled); the OK of the file dialogs shows their action (Copy, Move, New
  folder, Delete, Rename). The icons are a 4.5 KB subset of Fluent UI System Icons (MIT, in
  `NOTICE`, shipped in the package), compiled in as a font that `scripts/icon-font.sh` writes;
  `theme::layout::icon_button` is the one helper. Display only - no command, no MCP tool.
- **Several queue lists, saved and loaded** (RC-010-15). The queue holds named lists ("Backup
  NAS", "Upload web server"), each filled, ordered, started and stopped on its own, while the
  lanes and limits stay shared: lists on different targets run side by side, two lists on one
  disk or server take turns. A new or loaded list starts stopped and holds its jobs queued; the
  queue window shows one list at a time with New, Rename, Delete, Start/Stop, Save and Load, and
  moves a job to another list; F2 in the F5/F6 dialog puts the job into the chosen list and
  remembers it (`ops.copy_to`/`ops.move_to` take `queue`). A saved list keeps its copies and
  moves (paths and connection ids, no secret) in migration 0015 (`saved_queues`,
  `saved_queue_entries`, durable), optionally loaded again at the start; an entry whose
  connection was deleted is named as not loadable. New commands `queue.lists`, `create`,
  `rename`, `delete`, `start`, `pause`, `assign`, `save`, `load`, `delete_saved` (destructive)
  with MCP tools of the same names; new error codes `queue_list_not_found`, `queue_list_fixed`,
  `queue_name_invalid`, `saved_queue_not_found`, `queue_list_empty`.
- **Column widths and the panel divider draggable** (RC-010-20). The gap left of a fixed
  column's title in the file lists' header and the gap between the panels are grips (resize
  pointer): dragged, they set the column's width (the name takes the rest) and the panels'
  shares; a double-click restores the column's default width and the 50:50 split, as does the
  palette entry "Divider to 50 %" (no key). Widths are shared by both panels as in Total
  Commander, scale with the list font and give way down to their least widths in a narrow panel
  so the name keeps 80 pixels; each panel keeps 240. Stored on release as the unprotected
  settings `columns.{ext,size,packed,date,rights}_width` and `panels.split_permille`
  (Appearance), so MCP reads and sets them with `settings_get`/`settings_set`; no new command.
- **Archives across a restart, F3 and F4 inside an archive** (RC-030-02). A tab inside an
  archive comes back after a restart with the archive's columns; when the archive file is gone
  it opens the folder that held it (or the nearest one above) and the status line says so, with
  the path written through the archive file. Tabs selected or opened inside an archive keep the
  archive's columns too. F3 shows a file inside an archive in Lister; F4 hands the editor a
  read-only copy under `%TEMP%\rcommander\open-<pid>-<n>` instead of refusing.
- **F5 out of an opened archive** (RC-030-03). The copy dialog's `ops.copy_to` opens the archive
  backend for the queue, so a folder copies out with its structure, implied folders included;
  `ops.copy_to` into an archive and `ops.move_to` out of one are refused with
  `archive_read_only` like `ops.copy`/`ops.move`. Conflicts are the queue's question in the known
  dialog; "skip all" answers every later one (engine and window tests).
- **Long server listings shown as they arrive, owner column** (RC-060-02). `Vfs::list_batches`
  sends a listing in batches (SFTP one per `READDIR` answer, every other backend all at once);
  a panel whose listing runs longer than 200 ms shows what came, the status line counts it, and
  the rest follows sorted in the panel's order with cursor, selection and counted folders kept
  (`panel.navigate` answers `loading: true` meanwhile). Another folder, a refresh, a flat view
  or a tab ends the running listing, and SFTP stops reading after the block in flight; a listing
  that breaks off keeps what arrived and says why. `Entry` has an optional `owner` (user and
  group): from the SFTP `longname` (the attributes' numbers for `stat`), by name for local
  folders on Unix (`nix`), none on Windows, FTP and in archives; `list_dir`, `files_stat` and
  the search hits report it. The file lists get an "Owner" column, off by default (settings
  `columns.owner`, `columns.owner_width`); no new command.
- **Robustness and performance, stage 1** (RC-080-04). Every call on this machine's drives has a
  time limit (`rc_vfs::TimeoutFs`: 20 s for a call on one path and for a stream's step, 300 s for
  a listing once its folder answered) and ends with the new code `timed_out`; Escape stops a
  folder that keeps the panel waiting (`panel.cancel_io`, code `cancelled`; MCP omitted). Fault
  injection on the test servers: a silent SFTP server during an upload and a listing, an FTP
  server that stops sending, an SSH terminal whose server ends or goes silent. `scripts/perf.sh`
  measures large local folders through the engine (`crates/rc-engine/examples/perf.rs`), method
  and tables in `docs/performance.md`.
- **Import from Remote Desktop Manager** (RC-050-11). "Import RDM export..." under the
  connection manager's tree reads an export written without a master key (`.rdm`, XML, at most
  16 MiB, DTDs refused) and imports its SSH entries (SSH shells, PuTTY SSH, SFTP, SCP) into
  "Imported from Remote Desktop Manager", RDM's folders inside; preview first, FTP and FTPS
  listed as not supported yet (they follow later), RDP, VNC and the like as not supported, a
  protected export refused (`rdm_encrypted`). A second import finds its entries by RDM's ID and
  updates host, port, user and key path. Passwords are not taken: RDM's `SafePassword` is
  undocumented obfuscation (stage 2 No-Go). MCP tool `import_remote_desktop_manager` (preview by
  default, only `.rdm` files, no password); the MCP reading tools refuse `.rdm` files like
  `wcx_ftp.ini` (`rc_engine::RDM_EXPORT_PASSWORDS`).
- **Menus, tabs and terminal sessions by keyboard** (RC-080-16, part B). Ctrl+Shift+A (Total
  Commander's key, a window key of the keymap) lists the active panel's tabs, also those behind
  `»`; while the panel shows its terminal it lists the terminal's sessions instead and works from
  inside the terminal (a reserved key of the widget). In the lists Enter shows, Delete closes, and
  Shift+F10 or the Menu key open a tab's menu; Shift+F10 in the drive menu (Alt+F1, Alt+F2) opens
  the context menu of the drive under the cursor. A letter takes the one entry of a menu starting
  with it, or walks several (file and drive context menus, the tabs' popups). Ten of the 18
  commands without a way in got one in `reach.json` (checksums, split and combine through their
  dialogs, `compare.files` through the diff window, `compare.dirs` through the synchronize dialog,
  the host-key commands through the settings' Host keys page of RC-050-07); a test pins the eight
  that keep none to their written reasons. No new engine command, nothing for MCP.
- **Host keys page in the settings** (RC-050-07). One table of the trusted SSH host keys and FTPS
  certificates (server, port, type, SHA-256 fingerprint, trusted since), a search that also finds
  a hashed name by its host, Remove after a question (Delete, Enter, Escape keeps it) and the
  import of the user's own `known_hosts` with a note of new, known, changed and skipped entries;
  all through the existing `hostkeys.*` and `certificates.*` commands. Nothing on the page trusts
  a key; MCP still only lists them (`hostkeys_list`); no new command.
- **Every dialog by keyboard: the focus ring** (RC-080-16, part A). Tab and Shift+Tab go round
  every control of the dialog on top - text fields, checkboxes, option groups, pick lists, lists
  and trees, buttons - in reading order and come round, as in a native Windows dialog; the
  control with the keyboard shows WinUI's focus ring (2 px in the text colour). Enter presses the
  focused button, else the default one; Space presses a button or toggles a checkbox; the arrows
  choose in a pick list or option group. One building block, `theme::focus::Stop`, wraps a
  control; `theme::layout`'s buttons are stops, every dialog's checkboxes, pick lists, option
  groups and lists are wrapped (repo lint `focus_ring`), `app/field_walk.rs` walks them with the
  text fields. Dialogs without Tab got it (database, vault offer, SSH command, MCP question, drag
  question, queue window, diff window, file-operation questions and progress, hotlist editor);
  the connection manager follows the ring (filter, tree, buttons, form); multi-rename walks the
  ring instead of its fields; the SSH command and login-script editor take Enter as their default
  button. The MCP question opens with the ring on Deny and keeps Allow click-only. No new
  command.
- **F10 closes and quits; deleting for good where there is no recycle bin** (RC-080-17, owner
  2026-10-18). With a dialog open F10 does what Escape does, also from a text field; without one
  it quits rCommander through the new command `app.quit` (`GuiOnly`, MCP `omitted`: an agent
  never closes the person's window), and so do the main window's X and Alt+F4. With jobs running
  or waiting it asks first (Cancel the default; the queue is kept for the next start). In a
  terminal panel F10 stays the shell's. `keymap/tc.json` lists F10 as differs. New settings,
  readable and settable over MCP: `keys.f10` (`close_and_quit`, `close_dialogs`, `off`) on the
  new Keyboard page, `app.confirm_quit_with_transfers` and `delete.permanent_without_trash` (off
  by default) on the Transfers page. With the last one on, F8 and Delete where the folder has no
  recycle bin (a server, a network share or drive, WSL; Linux and macOS) open Shift+F8's
  question, which says it deletes for good, and delete permanently after OK; `ops.delete` and
  MCP's `ops_delete` are unchanged.
- **A native menu bar** (RC-080-18, owner 2026-10-18). The main window has the system's menu bar
  on Windows - File, Mark, Commands, Net, View, Configuration, Help, grouped as in Total
  Commander - built with `muda` 0.21 (MIT or Apache-2.0, no GTK). Every entry is a row of the
  command palette by its name and runs what that row runs; its key is shown from the keymap, no
  second binding table. Alt highlights the bar and Alt with an underlined letter opens a menu
  (a window subclass posts `SC_KEYMENU`, which winit never asks Windows for); F10 stays the close
  and quit key (RC-080-17). The bar, its popups and the Explorer's context menu are drawn dark
  with the app's dark look (the popups through uxtheme's undocumented `SetPreferredAppMode` and
  `FlushMenuThemes`, from Windows 10 1903 on, light where they are missing; owner 2026-10-18); the
  bar is greyed out while a dialog is open and attached without shrinking the window. The
  setting `appearance.menu_bar` hides it. The connections, database and settings links left the
  status bar for the menus. No new engine command; macOS (the system's menu bar) and Linux (no
  GTK) are written down in the job file.
- **Keys into the vault from the ssh_config import** (RC-050-06). A host ticked "Key into the
  vault" has its first `IdentityFile` taken in after the import (`secrets.import_key`), the master
  password asked only then. The result stands under the host's row; an encrypted key gets a
  masked passphrase field and "Take key", a wrong passphrase is said there, and one key that
  fails leaves the others going. `secrets.import_key` now reads only a key file on this computer
  (a drive or absolute path, or a WSL distribution's share): a network share, a device path, a
  URL or a relative path is refused with `key_path_refused` before the vault or the file is
  asked, so an `IdentityFile` cannot make the window open a share; the same rule holds at
  connect time for a connection's key path and a quick connection's key (a key in the vault
  still comes first). Over MCP the import never takes a key (`secrets.import_key` stays
  `gui_only`). No new command.
- **Drive line as in Total Commander** (RC-010-22). Each panel's drive line stands out (its own
  tone and a hairline, the active panel's in the accent), its drive button carries an arrow, the
  volume name follows in brackets (a server's or WSL distribution's name for those), and the line
  ends with `\` and `..`, which run the keymap rows `root_folder` and `parent_folder`
  (`panel.navigate`), disabled at a root; name and free space are shortened in the middle when the
  panel is narrow. New settings `panels.drive_line_volume` and `panels.drive_line_buttons`
  (Appearance, on by default). The line moved into `app/drive_bar/line.rs`. No new command.
- **Archives against 7-Zip and GNU tar** (RC-030-04). An opt-in test,
  `rc-ops/tests/external_tools.rs` (`--run-ignored only`), packs every format and has 7-Zip and
  GNU tar test, list and unpack it byte for byte, and opens and unpacks what those tools pack;
  a missing tool skips its half.
- **Live SFTP tests against real servers** (RC-080-14, SFTP part). `scripts/live/sftp/run.sh`
  starts OpenSSH servers in Docker (Alpine pinned by digest, 127.0.0.1 only, dummy credentials),
  runs the opt-in suite `crates/rc-engine/tests/live_sftp.rs` (`#[ignore]`, skipped without the
  servers) and removes every container afterwards. The engine without a window checks host keys
  (no login attempt before trust, a changed key refused with both fingerprints and replaced only
  by `hostkeys.replace`), the SFTP panel, a big file up and down byte for byte with `.rcpart`,
  time stamps, cancel and move, a quick connection, server to server, resume after dropped
  sessions, a hanging network, spent retries and a restart, the `sudo -i` login script,
  `ssh.exec` and a locked vault.
- **Export and import of settings and connections** (RC-080-19). The database dialog gains
  Export and Import (Configuration menu, palette, the settings' Import/Export page): settings,
  connections with their folders and login scripts, trusted host keys and FTPS certificates,
  hotlist and tabs, each part chosen, into one `.rcexport` file - unencrypted, or sealed with an
  export password of its own (argon2id, XChaCha20-Poly1305; `rc_vault::seal_export`), never the
  vault's key. Passwords, keys and passphrases go only on request, into an unencrypted file only
  after its warning. The import reads the file as hostile input (8 MiB, format, version, seal,
  caps per field), previews every row as new, already there, changed or not imported, writes
  secrets straight into the vault and recognises connections by their mark, so a second import
  adds nothing. A changed host key or certificate, a protected setting and a connection whose
  server changes while it has stored secrets are written only when ticked; a wrong password or
  a damaged file changes nothing. `config.export` and `config.import` are GUI only (no MCP
  tool); the last export's parts and encryption are the settings `exchange.export.*`.
- **One entry for every live suite** (RC-080-14). `scripts/live-tests.sh [sftp] [ftp]` runs the
  SFTP suite and the FTP suite under one build lock, every suite even after one failed, removes
  every `rc-live-*` container (the FTP suite's unnamed test runners too) on success, failure and
  Ctrl+C, and fails when one is left; a script test (`scripts/tests/live-tests.sh`) holds that
  with a stand-in `docker`. New in the suites: `rcommander mcp` served headless by the binary
  itself (`crates/rcommander/tests/live_mcp.rs`: connection tree, listing, a copy both ways,
  `ssh_exec` refused without a person and run with a code, an untrusted server refused), and FTP
  server to server (`live_ftp_s2s_*`: FTP to FTP, FTP to SFTP and back, on vsftpd, pure-ftpd and
  ProFTPD, with an OpenSSH container in each FTP server's network namespace), and vsftpd on
  2128 listing `EPSV` in `FEAT` and refusing it - ProFTPD's denied `EPSV` leaves `FEAT`, so the
  fallback to `PASV` was never tried and a fault planted there stayed green; now it fails 4 of 4.
  The FTPS runs - explicit and implicit, the certificate questions - now run green on all three
  servers.
- **Several queue jobs at once** (RC-010-15, owner 2026-10-18). The queue window selects as the
  Explorer and Total Commander do (click, Ctrl+click, Shift+click, Space/Insert, Shift+arrows,
  Ctrl+A); the Reorder keys and buttons, *Move to list* and Delete take the selection, which keeps
  its order when moved and may split a batch. A context menu (right click, Shift+F10, the menu
  key) adds *Move to the end*, *Move to a new list...*, *Select all*, *Clear this list* and
  *Clear all lists*; one question names the started or unfinished jobs, which are cancelled as a
  single cancel does. Pause and resume moved from Space to P. Commands and MCP tools
  `queue.move_many`, `queue.assign_many`, `queue.discard`, `queue.clear` (Write, as
  `ops.cancel`); `queue.create` takes jobs, `queue.move` a step `back`.
- **Selecting files and folders with the mouse, as in the Explorer** (RC-010-02). Ctrl+click
  selects or deselects one row, Shift+click selects the rows from the last clicked one (else the
  cursor) to the clicked one in place of the selection before, Ctrl+Shift+click adds them; the
  cursor follows, `..` is never selected, the brief view works the same. A plain click moves the
  cursor only, as in Total Commander; the setting `mouse.click_clears_marks` (off) makes it clear
  the selection as in the Explorer, after a press on a selected row only when no drag follows. A
  click with Ctrl or Shift starts no drag. The marks are the engine's `panel.toggle_selection` and
  `panel.deselect_all`, so MCP sees them.
- **Checksum files verified with Enter** (RC-020-10). Enter or a double click on a `.sfv`,
  `.md5`, `.sha`, `.sha1`, `.sha256`, `.sha512`, `.b3` or `.blake3` file starts Ctrl+Shift+F10's
  check for exactly that file (the same `rc-ops` job and result list, bad lines first); the
  context menu of such files offers *Verify checksums*. The setting `checksum.enter_verifies`
  (Folders, on) turned off lets Enter open the file as before. The extensions are
  `rc_checksum::Algorithm::of_file_name`; `file_open` over MCP is unchanged.
- **Markdown preview in Lister and Quick View** (RC-020-09). A `.md` or `.markdown` file opens
  formatted - headings, emphasis, lists, quotes, code blocks in the viewer's font, tables, links -
  through iced's own `markdown` widget, in the theme's colours; `5` (Total Commander's formatted
  HTML view) switches to the text and back. Setting `viewer.markdown_preview` (Appearance, on).
  The file is foreign input: images are never loaded (alt text only), raw HTML is shown as text,
  links open only on a click and only as `http`, `https` or `mailto` through the system, as
  `file.open` hands a file; files over 4 MiB open as text with a note; reading and parsing run
  off the UI thread.
- **Two bars in the progress window, file and total** (RC-010-07, owner 2026-10-19). As in Total
  Commander's copy dialog: *File* shows the bytes of the file at work (from 0 at each file, from
  the offset for a continued one), *Total* the whole operation - every job of its batch, the
  finished ones kept, a job not counted yet estimated by the counted ones - with counts, speed
  and time left. Speed, time left and the time elapsed cover the whole operation too: measured
  over the batch's bytes and files in a 5 s window that goes on from job to job, the time left
  the longer of bytes and files left at their rates, "about" while a job is not counted yet; MCP
  keeps each job's own speed and time left. `rc_ops::Progress` carries `file_bytes_done` and `file_bytes_total` (copy,
  move, server to server, unpack, pack, archive test), and so does the MCP `ops_list` answer.
  Background rows and the queue window keep their one bar.
- **Robustness and performance, stage 2: budgets and a soak run** (RC-080-04). `scripts/perf.sh`
  also measures the start until the first panel's listing is there (a new database and one that
  is there) and the idle memory; `--check` fails when the idle memory, the peak at 1 000 000
  entries or the start time is over its budget (`scripts/lib/perf.py`). `scripts/soak.sh --hours
  H` runs the queue's copies, moves, deletes and folder creations for hours
  (`crates/rc-engine/examples/soak.rs`), samples memory, descriptors, threads and jobs, and fails
  on growth (`scripts/lib/soak.py`). The live 100 000-entry SFTP listing prints its memory.
- **`.nfo` and `.diz` files in the viewer, in code page 437** (RC-020-11; owner, 2026-10-19).
  `TextEncoding::Cp437` (DOS, a table of its high half - `encoding_rs` has none) joins the one
  text decoding; Lister and Quick View open a file whose extension is in `viewer.dos_extensions`
  (Settings, Appearance; default `nfo diz`, a new `extensions` setting kind) in CP437 and without
  wrapping, unless a byte-order mark, UTF-16 or non-ASCII UTF-8 says otherwise. `S` switches to
  CP437 as in Total Commander's Lister, `A` back to ANSI, `E` cycles through six encodings; the
  binary view shows CP437. MCP `files_read_text` detects it the same way and takes
  `encoding: "cp437"`.
- **Plugin contract and runtime, stage 1** (RC-100-08; owner, 2026-10-20). Three crates copied
  and adapted from rDownloader (26c8592a6): `rc-plugin-types` (`Failure`), `rc-plugin-api`
  (`rcommander:plugin@0.1.0` with `types`, `host`, `source`, `sink` and the viewer world exactly
  as `docs/plugins.md` shows it, the native `Viewer` trait) and `rc-plugin-host` (Wasmtime 49:
  shared engine, checksummed compile cache, imports only as the kind and manifest allow, manifest
  version 1, plugin locales; `ViewerPlugin` and a `ViewerSession` whose store lives for one
  document with fuel and deadline per call, fuel credited per byte read or written, cancellation
  through `should-stop` and the epoch, every answer validated, an in-memory execution log and
  suspension after `plugins.crash_limit` failures in five minutes). Tests run small components
  that crash, hang, flood the log and answer hostile output. Not in the window yet (RC-100-13);
  no new command, so no MCP tool. `wasm32-unknown-unknown` joins the toolchain, `wasm-tools`
  1.261.0 the pinned tools.
- **The bundled JSON viewer plugin, its logic** (RC-100-11; owner, 2026-10-20).
  `plugins/json-viewer/` (MIT, after rDownloader's `plugins/` at `26c8592a6`, shared fields in
  `plugins/metadata.toml`) offers `highlighted` and `tree` for `.json` and `.geojson`: tokens
  per line (`key`, `string`, `number`, `literal`, `punctuation`, `invalid`, at most 4096 a line),
  the text as in the file or indented (`[[settings]] format`, `as_is`/`pretty`), and a lazy tree
  whose nodes are value offsets, with containers over 1000 children in ranges and the first
  error as a node with line and column. `open` streams the file once in 1 MiB windows into an
  index bounded at 16 MiB (line checkpoints, ends, counts and anchors of large values);
  `tokens` and `children` read from the nearest checkpoint or anchor. Native unit tests, the
  100 MiB case `#[ignore]`d; the guest binding follows with the contract crate.
- **The bundled batch viewer** (RC-100-19): `plugins/batch-viewer/` (`rc-plugin-batch-viewer`
  0.1.0) for `.bat` and `.cmd`, built as the YAML viewer is (one streamed pass, a bounded line
  index, no dependency), output `highlighted` only. Commands, `if`'s words and switches as
  `keyword`; labels (also after `goto`/`call`) as `function`; `%x%`, `%~dp0`, `%%i`, `!x!` and
  the `%x:a=b%`/`%x:~0,3%` forms as `key`; strings, numbers, `rem`/`::` comments, operators,
  redirections and comparisons; `echo`'s text uncoloured but for variables. A `^` continuation
  and open `( ... )` blocks carry from line to line. The setting `encoding` (`auto`, `utf-8`,
  `cp850`, `cp437`, `windows-1252`; `auto` is UTF-8 when the file is, else cp850) with the three
  code pages as tables of the plugin; the text is always UTF-8 and token offsets refer to it.
  Contract 0.2.0, importing `settings`; native unit tests, the 100 MiB case `#[ignore]`d.

- **Plugins in the Configuration menu, tabs on the Plugins and Appearance pages** (RC-100-20).
  Configuration > Plugins... opens the settings on the Plugins page, tab Installed. One tab
  strip for a dialog page, `theme::page_tabs` (WinUI's pivot: accent bar under the chosen tab,
  one stop of the focus ring, the arrows and a click choose, Ctrl+Tab and Ctrl+Shift+Tab turn
  round in the settings window). The Plugins page has Installed (install with the preview, the
  table, the selected plugin) and Global settings (the `plugins.*` rows); a package's preview
  turns to Installed. Appearance has Theme and window, Fonts, Panels and lists, Viewer, each
  schema row in exactly one (`settings/tabs.rs`); the About page uses the same strip. The tab
  each page shows is kept for the session, never stored. No new command, no MCP tool.
- **Shared text encodings for the plugins, `crates/rc-plugin-text`** (RC-100-22). `Encoding`
  (UTF-8, UTF-16 LE and BE, Windows-1252, cp850, cp437; `FromStr` for the setting values
  `utf-8`, `utf-16le`, `utf-16be`, `windows-1252`, `cp850`, `cp437`), `detect(prefix, fallback)`
  (a byte-order mark of UTF-8 or UTF-16 and its length, else UTF-8 when the prefix is valid, a
  character cut at its end included, else the fallback) and the streaming `Decoder`
  (`push`/`finish`: a UTF-8 character or UTF-16 pair over a window boundary stays whole, what is
  invalid becomes U+FFFD as the standard library's lossy conversions write it). No dependency,
  MIT, builds for wasm32; a plugin takes `rc-plugin-text.workspace = true`. The code-page tables
  of the batch viewer moved here.
- **The bundled config viewer** (RC-100-22): `plugins/config-viewer/`
  (`rc-plugin-config-viewer` 0.1.0, contract 0.2.0 with `settings`) for INI and its kin (`.ini`,
  `.inf`, `.cfg`, `.conf`, `.editorconfig`, `.gitconfig`), registry exports (`.reg`), `.env`,
  Java `.properties`, TOML (`.toml`, `Cargo.lock`; `probe` declines other `.lock` files),
  `.gitignore` and `.gitattributes`, the format chosen by name. `highlighted`: sections, tables,
  arrays of tables and registry keys as `keyword`, keys, strings, numbers, literals (booleans,
  TOML dates), registry types, comments, punctuation, `invalid`; the state per checkpoint knows a
  `\` continuation, a quoted `.env` value, TOML multi-line strings, arrays and inline tables over
  lines. `tree`: the keys before the first section, then the sections; TOML tables nested by
  dots, `[i]` per array element; `.env`, properties and the git files flat; more than 1000
  children in ranges, at most 16384 sections kept. Setting `encoding` (`auto`: byte-order mark,
  else UTF-8 when the first 64 KiB are, else Windows-1252; `utf-8`, `utf-16le`,
  `windows-1252`), decoded through `rc-plugin-text`. One streamed pass, an index of at most
  16 MiB; tested natively up to 8 MiB, 100 MiB as an ignored test.

- **The bundled diff viewer** (RC-100-24): `plugins/diff-viewer/` (`rc-plugin-diff-viewer`,
  contract 0.2.0 without `settings`) for `.diff`, `.patch` and `.rej`, and for files starting
  with `diff ` or `From <commit> ` (`git format-patch`; `probe` declines any other `From `).
  `highlighted` first, with the fixed token classes: added lines `number`, removed lines
  `invalid`, hunk headers `keyword` with git's function context `function`, file and extended
  headers (`diff`, `index`, `---`, `+++`, modes, renames, copies, binary) `type-name`,
  `\ No newline at end of file` and the text outside the diff (a mail header, a signature)
  `comment`. Unified, combined (`@@@`, a column per parent) and context diffs (`***`/`---`,
  `!`); a hunk is counted by its header, so a removed `--- x` inside it stays a removed line.
  `tree`: a node per file (path, `+n -m`, new/deleted/renamed/copied/binary), its hunks under it
  (header, line count), ranges of 1000, at most 32768 files and 131072 hunks with a last node
  counting the rest. One streamed pass, index and tree within 8 MiB, the line state at every
  checkpoint; invalid UTF-8 as U+FFFD. `--- ` is no magic: a declining `probe` would take YAML
  documents starting so from the YAML viewer. Native unit tests, the 100 MiB case `#[ignore]`d.

- **The bundled PowerShell viewer** (RC-100-23): `plugins/powershell-viewer/`
  (`rc-plugin-powershell-viewer` 0.1.0) for `.ps1`, `.psm1` and `.psd1`, built as the batch
  viewer is (one streamed pass, a bounded line index of checkpoints with the lexer's state),
  output `highlighted` only. Keywords; `Verb-Noun` cmdlets and the names after
  `function`/`filter` as `function`; variables (`$x`, `$env:PATH`, `${a b}`, `$_`) and splatting
  `@args` as `key`, `$true $false $null` as `literal`; `[types]` and attributes as `type-name`;
  parameters, `-eq`-style operators, `| ; && || = += ..` and redirections as `operator`; strings
  with their variables and `$( )` coloured inside, here-strings of both kinds, numbers with
  `kb mb gb` and `0x`, `#` and `<# #>` comments. Strings, here-strings, block comments, `$( )`
  depth and a backtick continuation carry from line to line; a string left open at the end is
  `invalid`. The setting `encoding` (`auto`, `utf-8`, `utf-16le`, `windows-1252`; `auto` follows
  a byte-order mark, else UTF-8 when the file is, else Windows-1252) decodes through
  `rc-plugin-text`; the text is UTF-8 and token offsets refer to it. Contract 0.2.0, importing
  `settings`; native unit tests, the 100 MiB case `#[ignore]`d.

- **The bundled log viewer** (RC-100-25): `plugins/log-viewer/` (`rc-plugin-log-viewer` 0.1.0)
  for `.log`, `.out` and `.err` up to 1 GiB, output `highlighted` only, built as the batch viewer
  is (one streamed pass, a bounded line index). Levels in any of three cases - errors (also
  syslog's `err crit alert emerg`) `invalid`, warnings `function`, `INFO NOTICE` `type-name`,
  `DEBUG TRACE VERBOSE` `comment` - also as `[ERROR]`, `level=error`, `"level":"error"`, logcat's
  `E/Tag:` and glog's `E1020`; ISO 8601, clock, syslog, Apache, logcat and Unix-seconds
  timestamps `number`; IPv4/IPv6, URLs and Windows/Unix paths `literal`; `key=value` and
  `"key":` `key`; quoted strings; Java, .NET, JavaScript and Python stack-trace lines
  `type-name`; brackets. Settings `level_colour` (`word`, `line`: the whole line of an error or
  warning and its stack trace in the level's colour, the one state carried over lines) and
  `encoding` (`auto`, `utf-8`, `utf-16le`, `windows-1252`) through the shared `rc-plugin-text`,
  lines split by UTF-16 unit; the text is UTF-8 and token offsets refer to it. With `word` the
  pass lexes nothing; a line is lexed once from its start. Contract 0.2.0, importing `settings`;
  native unit tests, 8 MiB in the normal run, the 100 MiB case `#[ignore]`d.

- **The bundled web code viewer** (RC-100-26): `plugins/web-viewer/` (`rc-plugin-web-viewer`,
  contract 0.2.0 without `settings`) for `.html`, `.htm`, `.xhtml`, `.vue`, `.css`, `.scss`,
  `.less`, `.js`, `.mjs`, `.cjs`, `.jsx`, `.ts`, `.mts`, `.cts`, `.tsx`, `.php`, `.phtml`;
  `highlighted` only, no setting. One lexer module per language (HTML, CSS with SCSS and LESS,
  JavaScript with TypeScript and JSX, PHP) under a stack of frames that is the line state at
  every checkpoint: `<script>` and `<style>` (dialect by `lang`/`type`), `style` and `on...`
  attributes, PHP's `<?php`/`<?=` anywhere in its page, a template string's `${...}`, JSX
  elements and their `{...}`; at most 64 deep, the rest of a deeper line `invalid`. An embedded
  language ends where a browser ends it (`</script` inside a string, an attribute's quote).
  JavaScript's regular expression against division by the token before it, across lines; TS
  type arguments and annotations. Invalid UTF-8 is written as U+FFFD, token offsets count the
  text written. One streamed pass, an index of at most 8 MiB; native tests up to 8 MiB, 100 MiB
  as an ignored test.

- **The bundled SVG viewer** (RC-100-28): `plugins/svg-viewer/` (`rc-plugin-svg-viewer`,
  contract 0.2.0 with `settings`) for `.svg` and `.svgz`, `probe` taking `<svg` in the first
  64 KiB or a gzip stream. `image` first - drawn with resvg 0.45 (no default features: `text`,
  `raster-images`) as `rgba:<w>x<h>`, straight alpha, the longest side the setting `size` (`512`,
  `1024`, `2048`), the background the setting `background` (`transparent`, `white`, `black`), an
  SVG without a size at its `viewBox` - then `highlighted`, the source coloured by the XML
  viewer's lexer and line index taken as a library (`rc-plugin-xml-viewer`). Text in Lato Regular
  (OFL-1.1, `fonts/`), the only font, for every `font-family`. Only `data:` images; an `href` to a
  file or `http(s)` resolves to nothing, a gzip stream in a `data:` URL is not inflated. A file
  and an inflated `.svgz` at most 64 MiB; a document nested deeper than 256 elements is refused
  by a byte scan before anything parses it (roxmltree recurses per level), also inside a
  `data:` URL; one whose `<use>` references expand beyond 2^20 elements before usvg builds it
  (one iterative pass, cycles counted once).
  Limits 256 MiB, 30 s, 10^10 fuel.
- **Settings reference generated from the schema** (RC-100-09). `scripts/settings-reference.sh`
  writes the wiki page `reference/settings.md`: every row of `SETTINGS`, page by page in the
  settings dialog's order (Appearance by its tabs), with label, key, values, default, help text
  and whether it is protected or needs a restart (labels and titles without their `&`
  access-key marks, as the window draws them); plugins' own settings link to
  `using/plugins.md`. It compiles nothing: `scripts/lib/settings_reference_rust.py` evaluates the
  schema's `const` items and `const fn` helpers, following constants into `rc_ops`, `rc_vault`
  and `rc_plugin_host`. `--check` (a stage of `check.sh --preflight`) exits 1 on a stale page and
  2 when a row does not read (named), a spec constant is missing from `SETTINGS`, or a text, page
  or kind is unknown; `scripts/tests/settings-reference.sh` covers it.

### Changed

- **Version 0.6.0**: copy and paste in terminals as in Windows Terminal (RC-040-07: Ctrl+C, a
  right click and Shift with the mouse copy, Ctrl+V pastes, a program's OSC 52 copy reaches the
  clipboard), Alt with a letter left to a terminal (RC-080-18), a new folder made at once
  (RC-010-14), the active panel's border all round and the MCP bridge ending with rCommander
  (RC-000-05), for Windows and Linux. `scripts/set-version.sh 0.6.0`; the packages are
  `rcommander-0.6.0-windows-x64.zip` and `rcommander-0.6.0-linux-x64.tar.gz`.
- **Version 0.5.2**: executing MCP calls allowed for a while on their terminal or connection
  (RC-010-27) get a package of their own, for Windows and Linux. `scripts/set-version.sh 0.5.2`;
  the packages are `rcommander-0.5.2-windows-x64.zip` and `rcommander-0.5.2-linux-x64.tar.gz`.
- **Version 0.5.1**: terminal programs ending with rCommander (RC-040-06) and the clearer
  login-script editor (RC-050-13) get a package of their own, for Windows and Linux.
  `scripts/set-version.sh 0.5.1`; the packages are `rcommander-0.5.1-windows-x64.zip` and
  `rcommander-0.5.1-linux-x64.tar.gz`.
- **Version 0.5.0**: the menu bar drawn on Linux (RC-080-33) gets a package of its own, for
  Windows and Linux. `scripts/set-version.sh 0.5.0`; the packages are
  `rcommander-0.5.0-windows-x64.zip` and `rcommander-0.5.0-linux-x64.tar.gz`.
- **Version 0.4.7**: the setting whether Space moves the cursor on (RC-020-13) gets a package
  of its own, for Windows and Linux. `scripts/set-version.sh 0.4.7`; the packages are
  `rcommander-0.4.7-windows-x64.zip` and `rcommander-0.4.7-linux-x64.tar.gz`.

- **Version 0.4.6**: shared credentials for several connections (RC-050-12) get a package of
  their own. `scripts/set-version.sh 0.4.6`; the Windows package is
  `rcommander-0.4.6-windows-x64.zip`.

- **Version 0.4.5**: the Windows Credential Manager as a secret source (RC-100-37) gets a
  package of its own. `scripts/set-version.sh 0.4.5`; the Windows package is
  `rcommander-0.4.5-windows-x64.zip`.

- **Version 0.4.4**: masked plugin settings and the secret-source marks in the Plugins list
  (RC-100-36) get a package of their own.
  `scripts/set-version.sh 0.4.4`; the Windows package is `rcommander-0.4.4-windows-x64.zip`.

- **Version 0.4.3**: a connection's secret from a secret source (RC-100-34) gets a package of
  its own. `scripts/set-version.sh 0.4.3`; the Windows package is
  `rcommander-0.4.3-windows-x64.zip`.

- **Version 0.4.2** (owner, 2026-10-22: "das 0.4.2-Paket mit TESTLIST neu bauen"): the
  extension in the rule's colour and the settings' scroll bar at the right edge get a package of
  their own. `scripts/set-version.sh 0.4.2`; the Windows package is
  `rcommander-0.4.2-windows-x64.zip`.

- **Version 0.4.1** (owner, 2026-10-22: "halt paket 0.4.1"): the colour dialog of the Colours
  tab and the flate2 fix get a package of their own. `scripts/set-version.sh 0.4.1`; the Windows
  package is `rcommander-0.4.1-windows-x64.zip`.

- **Version 0.4.0** (owner, 2026-10-22: "RC-100-43 umsetzen und in version 0.4 builden"): the
  colours as in Total Commander get a minor version. `scripts/set-version.sh 0.4.0`; the Windows
  package is `rcommander-0.4.0-windows-x64.zip`.

- **Version 0.3.1** (owner, 2026-10-22): the fix for the lost graphics device and the flooded
  error log gets a package of its own. `scripts/set-version.sh 0.3.1`; the Windows package is
  `rcommander-0.3.1-windows-x64.zip`.

- **Version 0.3.0** (owner, 2026-10-22: "wir gehen mir dem nächten build auch auf version
  0.3"). `scripts/set-version.sh 0.3.0`: the workspace, `Cargo.lock`, the SDK template's
  `min_app_version` and the CI template's release; the Windows package is
  `rcommander-0.3.0-windows-x64.zip`.

- **MCP tools dispatch through one helper** (RC-080-27). `RcMcpServer::dispatch_mcp` (and
  `dispatch_as` with a view) replaces the 36 hand-written `respond(dispatch_mcp(..))`
  expressions and the three private wrappers in `rc-mcp`'s tool modules; the confirmation code
  takes its hex from `rc_engine::exchange::hex`. Tool names, schemas, answers, policy and
  masking are unchanged.
- **Two dependencies fewer: `fs4` and `dunce`** (RC-080-31). The free and total space of a drive
  and `Vfs::free_space` come from one function, `rc_vfs::disk_space` (`GetDiskFreeSpaceEx`
  through `winsafe` on Windows, `statvfs` through `nix` elsewhere); the `\\?\` prefix of a
  symlink's target is stripped by `rc-vfs`'s own `strip_verbatim`, also for `\\?\UNC\` paths.
- **Quick search, filter and masks compare without allocating per name** (RC-080-30).
  `rc_ops::mask::wildcard` takes the name as any cloneable iterator of characters and
  `rc_ops::mask::lowercase` lowers a name on the fly, so a keystroke in a folder of 100 000
  entries no longer makes two heap allocations per entry; `registry::spec` looks a command up in
  a map instead of walking the table. `TermSession::open_local` (no caller) is gone, the
  duplicate `rc-plugin-types` dev-dependency of `rc-engine` too, and eight functions only tests
  call are built for tests only.

- **One definition per GUI helper** (RC-080-26). The seventeen local copies of `theme::fit::line`
  and `label` in `crates/rcommander/src/app` are gone: `fit::label`, `fit::label_or_glyph` and
  `fit::hint` join `fit::line` and `fit::prose`; `app/escape.rs` exports `enter()` beside
  `escape()`, and the four copies and the hand-written `Enter`/`Escape` comparisons use them;
  `layout::dialog_title` draws a head's title, `Message::titled_head` and `Message::overlay`
  build the head and the card the simple dialogs share. No text size, font, wrapping or width
  changes.
- **One helper each for the small conversions every crate repeated** (RC-080-29). `rc-vfs`
  now carries `unix_time` and `unix_seconds` (seconds since 1970 to a time and back, never a
  panic on a server's or an archive's number), `Entry::modified_unix`, `Attributes::from_mode`
  (the read-only rule of a Unix mode), `drive_letter` and `split_name` (a name's stem and
  extension as Total Commander splits them); the archive readers, the SFTP and FTP listings, the
  conflict and tar writers, the MCP answers, the sort key, the command line, the imports and the
  key-path guard call them. `rc-plugin-host` encodes hex in one place. A search date bound past
  what the clock can hold no longer panics the engine. Call sites whose edge cases differ keep
  their own code.

- **One helper per test set-up** (RC-080-32). The hand-written folder trees of the engine's and
  the app's tests are tables for `test_support::tree` and the app harness's `tree`; the app's
  `harness()` copies call the `Harness` constructors (`open_on_db` and `open_with_db` are new);
  `rc-term`'s three fake back ends are one `test_support::FakeBackend`, the viewer's three fake
  document sources one `harness::FakeSource`. No test and no assertion changed.
- **One set-up for the MCP server's tests** (RC-080-28). `rc-mcp`'s `test_support::Fixture`
  builds what 46 test files built by hand - a temporary root, a headless engine, a database and
  the context - with `with_db`, `with_codes`, `with_vault`, `with_created_vault` and
  `with_agent_sources` for the deviations; the integration tests include the module by `#[path]`.
  No test checks anything else than before.
- **A file goes to the next plugin when `probe` declines** (RC-100-27). `ViewerPlugins::claim`
  becomes `claims`, the plugins asked in turn: the one `plugins.associations` assigns (within its
  `max_size`; too large, the file goes on to the others), then those whose extension matches,
  then those whose magic matches, each by name, no plugin twice, at most four; images and
  Markdown stay built in unless assigned. `open` asks them in turn: only a `false` from `probe`
  moves on, a failure stays the notice over the built-in viewer and counts towards suspension,
  the stop flag is checked before each `probe`; all declining leaves the built-in viewer. The
  diff viewer 0.1.1 has the magic `--- ` back, `probe` wanting a `+++ ` line after it: a YAML
  document starting `--- ` goes to the YAML viewer first, a `diff -u` saved without an extension
  to the diff viewer.

- **The preflight's 500-line rule reads `plugins/` and `sdk/`** (owner, 2026-10-20). `scripts/check.sh
  --preflight` looked only at `crates/` and `scripts/`, so a long plugin source surfaced first in
  the compiled `repo_lints/file_length` test - after the merge, for a wave agent who compiles
  nothing. The stage now walks `crates plugins sdk scripts`.

- **Version 0.2.0** (owner, 2026-10-20: "ja, heb die app-version mit scripts/set-version.sh auf
  0.2.0 an"). `scripts/set-version.sh 0.2.0`: the workspace, `Cargo.lock`, the SDK template's
  `min_app_version` and the CI template's release; the Windows package is
  `rcommander-0.2.0-windows-x64.zip`.

- **The queue window shows every job, and the background bar is its preview** (RC-010-25;
  owner, 2026-10-20). The jobs F5, F6 and F8 confirmed with OK run at once now appear in the
  queue window, on the default list, as a group of their own above the queued jobs, marked
  "Runs at once" - the finished ones with the finished. Pause, resume and cancel (per job and
  for all) work on them; moving them, putting them into a list and saving them are dimmed in the
  window and refused by the engine (`job_at_once`). They keep running at once. The bar under the
  panels shows the queue window's jobs in the window's order (one shared filter), the first
  `queue.strip_rows`, the job in the progress window aside; "N more in the queue" counts the
  rest. New setting `queue.show_at_once` (Settings, Transfers; on): off, the window lists only
  the queued jobs, the bar still shows every job and says "N more in the background". MCP:
  `queue_list` entries carry `at_once`, and the queue tools name the new refusal.
- **The background bar lists at most five jobs and steers them all at once** (RC-010-14; owner,
  2026-10-19). Opened, it lists the first `queue.strip_rows` jobs (Settings, Transfers; 1 to
  50, 5 by default), the running ones first, and how many more the queue window has; each row
  keeps Pause and Cancel. Its header has *Pause all* / *Resume all* and *Cancel all* for every
  background job, and one *Show* beside *Queue* instead of one per row - every job of a batch
  showed the same operation. The bar is `app/file_ops/strip.rs` now.
- **F6 deselects its sources when it starts** (RC-010-07; owner, 2026-10-19), not only when they
  are gone: a long or queued move left them marked until it ended.
- **Copies from disk to disk survive a killed process** (RC-080-04). A local copy or move is
  written as `<name>.rcpart` and renamed when complete, like a transfer to a server (Total
  Commander writes in place), and every copy or move is kept in `transfer_jobs` from its
  submission - a job still waiting too -, so after a crash every job is back, paused, and
  continues its part; an overwritten file stays whole until the new one is. A share that stops
  answering counts as a lost connection: the part is kept and the job pauses as resumable.
- **Ctrl+R leaves a flat view** (owner 2026-10-18). In the branch view (Ctrl+B) or a find
  result shown in the panel, Ctrl+R (and F2) returns to the folder the view was made from, read
  again; Ctrl+B again still leaves into the folder under the cursor. A view change (hidden files)
  still reads a flat view again (`panel.refresh` command vs. `Engine::refresh`).
- **A tooltip only for a shortened name** (owner 2026-10-18). Table cells in the dialogs (find
  files, synchronize, queue, the connection tree, multi-rename's conflicts) show the whole value
  on hover only when it does not fit, as the file list already did (`theme::fit::overflows`);
  a folder tab shows its path on hover only when its title is shortened.
- **No visible text names Total Commander outside its import** (owner 2026-10-18). The About
  page's thanks and the help of the external viewer, quick search keys and Enter on archives no
  longer mention it; `docs/design.md` makes it a principle.
- **Command registry** (integration of wave 010-w3). Each `registry/<group>.rs` lists its own
  `Command` variants after their ids (`<group>_commands!`); `command.rs` builds the enum, the
  serde names and `Command::id` from the groups' lists, so no file holds every command. The Rust
  API and the JSON form `{"command": id, "params": ...}` are unchanged. `file.properties` answers
  over MCP as `files_properties` (`files_stat` stays the one-entry stat of `files.stat`).
- **One wildcard matcher** (follow-ups of wave 5, RC-010-02, RC-030-03). `rc_ops::mask` holds
  the only `*`/`?` matcher and Total Commander's selection mask (`;` lists, `|` exclusions, `\`
  for folders); the panels' Num+/Num- masks and the unpack mask share it (re-exported as
  `rc-engine`'s `mask`), and the search, synchronize, quick search/filter and ssh_config
  `Include` globs compare through it. No behaviour changes.
- **The import from Total Commander is in the settings** (RC-050-10). A new settings page
  Import has "Import from Total Commander..."; it opens the same import (hotlist, tabs and
  connections) over the settings, and Back, Escape or Close return to them. The connection
  manager's "Import TC..." button is gone; "Import ssh config..." stays. The command palette
  reaches the import through the settings.
- **Every dialog on the design guidelines** (RC-080-08, stage 2). The dialogs take their card
  (small 480, medium up to 680, large), their one button row at the bottom right (one primary
  button in the accent colour, extra actions at the left, unavailable ones disabled) and their
  danger colour (`theme::DANGER`) from the theme; the function-key look stays with the bottom
  bars. Paths and file names are shortened in the middle at the width they get, the whole value
  in a tooltip (`theme::fit`: `path_line`, `path_cell`, and `cell`, `cut`, `table_row` moved
  from the connection manager); prose, errors and keyboard help lines wrap. The copy progress
  window's path no longer runs out of its card; the queue window shows one-line rows with column
  shares, the selected job's counts under the list and one button row; find files, synchronize,
  diff, run over SSH and the login-script editor move their buttons into that row; settings and
  the login-script editor are large dialogs. Host-key and certificate dialogs draw the button the
  keyboard is on as the primary instead of a function-key button with an accent border.
- **Panels: tabs, drive bars, columns, stripes** (RC-080-08, owner 2026-10-18). Folder tabs look
  like tabs: the active one in the list's colour with rounded top corners, joined to its panel,
  the others dimmed with a hover fill; long titles shortened in the middle, the path in a
  tooltip. A drive bar too narrow for its drives shows those that fit, in order, and `»` for the
  drive menu instead of cutting them off. File-list cells are clipped to their column, a long
  name shortened in the middle with the whole name in a tooltip; the whole column header cell
  sorts. Every other row of the file lists and the dialogs' tables is tinted (`stripe_fill`),
  switchable with the new setting `appearance.alternate_rows` (on; Settings, Appearance; MCP
  `settings.get`/`settings.set`).
- **A close X in every dialog** (RC-080-15, owner 2026-10-18). Every dialog card starts with one
  head - its title at the left, a close X at the top right (`theme::layout::Head`); the X sends
  what Escape sends, so it cancels or closes exactly as Escape does in that dialog. The cards take
  the head as their first argument, so none is without one. Display only - no command, no MCP
  tool.
- **The settings in a window of their own** (RC-080-15). The app runs as an iced daemon; the
  settings open as a system window with title bar, X, minimum size and the app's icon, moved and
  resized freely and opened where they were left (`window.dialog.settings`, JSON like
  `window.geometry`; the first time centred over the main window). The window is modal: on
  Windows it is owned by the main window (stays in front, minimizes with it, own Alt+Tab entry),
  the main window is disabled while it is open, and a stored place off every monitor is moved
  back onto one before it shows. MCP, host-key, certificate and vault questions draw in the
  settings' window while it is open and bring it to the front; the file dialog of "Browse..."
  belongs to it. The title bar's X and Alt+F4 do what Escape does. The other large dialogs follow
  in this job.
- **Escape cancels every dialog, always** (RC-080-15, owner 2026-10-18). An Escape a text field
  captured counts as Escape while a dialog is open (`app/escape.rs`), so no dialog needs a second
  Escape any more; a job's conflict or error question now answers Escape and its X with Cancel,
  and the connection manager closes on Escape from its form and its filter too. The layers and
  what Escape does in each are in `docs/design.md` ("Keyboard first").
- **The connection manager opens in its filter** (RC-080-15, owner 2026-10-18). Ctrl+F puts the
  keyboard into the filter: typing filters at once, the arrows, PageUp and PageDown move the
  tree's cursor, Enter connects, Tab gives the tree the keys.
- **One queue job per file or folder** (RC-010-14, owner's Windows test 2026-10-18). A copy, move
  or delete of several sources - F5, F6, F8, a drop, `ops_copy`, `ops_move`, `ops_delete` - is now
  one job per source, submitted together so they stand side by side in their lane and start in
  the order selected (`rc_ops::per_item`, `Queue::submit_batch`); the commands answer with the
  jobs. The jobs of one operation share a batch: an answer "for all" holds for each and answers a
  sibling's open conflict, `Cancel` answered to a question (or preset) stops the siblings, the
  progress window passes from one to the next and its Pause, Resume and Cancel steer them all,
  while the queue window steers each on its own. The store keeps a batch's jobs in order with
  their batch, and a restart puts them back as siblings (`Queue::restore_batch`). New setting
  `queue.one_job_per_item` (Transfers, on; off: one job as before). The queue window's "Pause
  all" and "Resume all" are one button that follows the queue's state. No new command.
- **The queue in a window of its own, modeless** (RC-010-14, RC-080-15, owner 2026-10-18).
  Ctrl+Shift+Q opens the queue as a native window owned by the main window (`DialogWindow::Queue`,
  place and size kept in `window.dialog.queue`), which - unlike the settings' window - stays
  enabled: `DialogWindow::modal`, and `platform::dialog_window::show`/`close` lock and release
  the main window only for a modal one. Keys go to the window that has the keyboard (focus events,
  `queue_window/own.rs`); Escape, F10 and the X close the queue window, Ctrl+Shift+Q brings it to
  the front. Each running job shows its current file, bytes, speed and time left under its row.
  New setting `queue.window_own` (Transfers, on; off: the overlay as before); the `transfers.*`
  rows moved with the queue's into `settings/schema/transfers.rs`. No new command.
- **The large dialogs in windows of their own** (RC-080-15 stage 2, owner 2026-10-18). The
  connection manager, find files, multi-rename and compare/synchronize (the diff window over the
  synchronize dialog, one window) open as native windows with title bar and X, moved and resized,
  place and size kept in `window.dialog.<name>`. Multi-rename is modal, as in Total Commander;
  the others are modeless: their window takes the keys only while it has the keyboard
  (`dialog_windows/own.rs`), the panels keep theirs beside them. The title bar's X and Alt+F4 are
  Escape in that window, Ctrl+F, Alt+F7 or a new comparison bring an open one to the front, the
  small questions draw over the window that has the keyboard, "Run command" over the manager's
  window. New setting `appearance.dialog_windows` (Appearance, on; off: the cards over the main
  window as before). No new command. Also in windows of their own, modeless: each Lister (F3) -
  one window per open Lister, not owned by the main window as in Total Commander, all at one kept
  place (`window.dialog.lister`); Escape, F10 and the X close that Lister only, Quick View stays
  in its panel -, the checksum results and the login-script editor (beside the manager). A file
  operation's question that appears while a modeless dialog's window has the keyboard (the
  queue's too) brings the main window to the front (`App::question_to_front`).
- **A drive change follows the other panel** (RC-010-05, owner 2026-10-19). Changing to the drive
  the other panel shows - `d:` in the command line, the drive bar, the drive menu,
  `panel_change_drive` - opens the other panel's folder, as in Total Commander; otherwise the
  folder this panel last showed there, else the root, a folder that is gone passed over. The
  panel's own drive is not followed. Setting `drives.follow_other_panel` (page Folders, on).
- **F7 offers the name under the cursor** (RC-010-07, owner 2026-10-19). The new folder dialog
  starts with the name of the file or folder under the cursor, all of it selected, as in Total
  Commander; on `..` it starts empty. Setting `mkdir.prefill_cursor_name` (page Transfers, on).
- **File list names are cut at their end, their tooltip waits** (RC-080-08, owner 2026-10-19). A
  file or folder name too long for its column is shortened at its end (`Board.Games.2019.10…`)
  instead of in the middle, and the whole name shows only after the pointer rests on it for
  500 ms. Settings `appearance.name_cut` (`end`, `middle`) and `appearance.name_tip_delay`
  (0 to 5000 ms), page Appearance. Other tooltips still show at once.
- **Dependencies trimmed, every lint exception reasoned** (audit 2026-10-19). rc-mcp drops
  `thiserror`, rc-ops takes `secrecy` for its tests only; the workspace drops `iced_term`, `toml`
  and the unused features iced `lazy`, clap `env` and tokio `signal`; `blake3` and rc-checksum's
  `sha2` come from `[workspace.dependencies]`. Clippy's `allow_attributes_without_reason` is on
  and every `allow` has its `reason`; AGENTS.md lists the modules that allow `unsafe_code`.
- **One size parser, one type for the recent-entries lists** (audit 2026-10-19).
  `format::parse_size` reads the split dialog's part size and the find-files size fields, which
  now take a decimal too (`1.5M`, `1,5 GiB`); `app/mru.rs` keeps the command line, mask and
  search histories under their settings and limits as before.
- **One question desk for host keys and certificates** (RC-080-22; audit 2026-10-19). The SSH
  host-key and FTPS certificate questions share `rc-engine`'s `QuestionDesk`: at most 32 open,
  the oldest dropped, ids never reused, one question per server, key and kind, and "once" grants
  void 300 s after the answer - at that instant already. Behaviour, events and the GUI-only
  answers are unchanged; the expiry edge and the full queue have tests.

- **`Engine::dispatch` is split by registry group** (RC-080-20; code audit, 2026-10-19). Its arms
  moved unchanged from the one 479-line `match` in `rc-engine/src/dispatch.rs` into
  `dispatch/arms/<group>.rs`, one `<group>_arms!` list for each `registry/<group>.rs`, which
  `dispatch_match!` folds back into one `match` without a catch-all arm: a command without an arm
  still does not compile. No behaviour changes.
- **One text decoding for the viewer, compare, comments, the imports and the content search**
  (RC-080-21; audit 2026-10-19). `viewer/encoding.rs` detects and decodes for all of them
  (`detect_whole`, `decode_text`: a byte order mark, UTF-16 without one, valid UTF-8, else
  Windows-1252), on `encoding_rs` instead of its own Windows-1252 table (identical for all 256
  bytes). `descript.ion` and Total Commander INI files now also read UTF-16; the content
  search's automatic encoding detects as the viewer does and so finds text in ANSI files and
  UTF-16 without a mark. Deliberately different, with the reason in the code: TC passwords,
  Remote Desktop Manager exports and `wsl.exe` output.
- **The standalone dialogs open in modal windows of their own** (RC-080-23, stage 1; owner,
  2026-10-19). While `appearance.dialog_windows` is on, backup, restore, export and import, the
  properties (occupied space, link, comment), quick connect, map and disconnect a network drive,
  pack and unpack, the checksum forms (create, split, combine), the hotlist dialog and "Run
  command" are windows of the system as in Total Commander: title bar, X, moved and resized,
  their place kept (`window.dialog.<name>`), the first field with the keyboard; the main window
  waits while one is open, and its file-operation question, drag question and queue card take
  no key meanwhile. The archive password stays a card; the database dialog from the settings
  still takes their place. The unlock prompt a connection asked for alone now shows over the
  settings' or multi-rename's window and has the keys there (it drew nowhere). `app.rs`'s dialog
  key arms moved to `app/dialog_keys.rs`, what each window draws to `dialog_windows/kinds.rs`.
- **Copy, move, new folder, delete, the job questions and the progress window open in windows
  of their own** (RC-080-23, stage 2a; owner, 2026-10-19). While `appearance.dialog_windows` is
  on, the dialogs of F5, F6, Shift+F5, F7, Shift+F4, F8 and Shift+F8, a job's conflict and error
  questions and its progress window are modal windows as in Total Commander, each with its own
  place (`window.dialog.transfer`, `new_item`, `delete`, `conflict`, `job_error`, `progress`)
  and a short title; the access keys and the focus ring work inside. A job's question is a
  window on top - of the progress window, and of another modal dialog's window for a background
  job, no longer waiting for it - and comes to the front for each new question. Escape, F10 and
  the title bar's X act in the window they belong to (cancel the question, close the dialog,
  send the progress to the background strip). The small dialogs' windows are hidden when they
  close and shown again at the next opening, so F7 and F8 open without a window to make. Every
  dialog window now shows when it is ready and closes only once shown, so a dialog closed
  during its opening cannot leave the main window locked; the debug log has each window's time
  to the screen. Off, the file operations stay cards (`dialog_windows/file_ops.rs`,
  `file_ops/window.rs`, `DialogWindowMsg`).
- **The small questions open in windows of their own** (RC-080-23, stage 2b; owner,
  2026-10-19). While `appearance.dialog_windows` is on, the MCP call's confirmation, a host key,
  a certificate, the offer to remove the unused vault, quitting while jobs run, the unlock prompt
  a connection asked for alone, an archive's password, the question before a large fetch and the
  synchronization's confirmation are windows of the system (`DialogWindow::Question`, place
  `window.dialog.<question>`), one at a time - the top one in the order their cards take the
  keys, the others wait. Each is owned by and locks the window it would hide behind - the front
  modal dialog's, else the main window (restored first); the compare window for the
  synchronization's confirmation, which leaves the panels working -, closes before that window
  does and opens again over a modal window that appears after it; it comes to the front with
  its taskbar button flashing. Its keys are its own while it, the main window or the window it
  locks has the keyboard; Escape, F10 and the X answer as on the card. The MCP window opens on
  Deny and only a click allows; a changed host key or certificate keeps the red border. Off, the
  cards stay (`dialog_windows/questions.rs`, `question_window.rs`).
- **Saving a connection is one engine command, `connections.save`** (RC-080-25; code audit
  2026-10-19, finding e). The connection manager's form - fields, secret changes (set, take a
  key file in, remove), login script and drive-bar mark - is stored in one transaction of
  `rcommander.db` instead of up to seven commands in a row; everything that can be refused
  without writing (fields, a blank secret, the vault, the key file and its passphrase) is asked
  first. New MCP tool `connections_save` for the fields, login script and mark in one call (no
  secrets: `secret_not_accepted`, `gui_only`; naming `login_script_id` is exec).

- **The tests share their set-up** (RC-080-24; code audit 2026-10-19, finding d). Test
  backends that wrap another implement `rc_vfs::testing::Forward` and override only what they
  change (the `memory` feature, now also a dev feature of rc-engine and rc-checksum); the two
  copies of `Trickle` are one (`rc_vfs::testing::Trickle`). `rc-engine` and `rc-mcp` have a
  `#[cfg(test)]` `test_support` module (engines, folder trees, fast vaults, expected outcomes;
  the rmcp client and tool call), the app's `Harness` has `headless`, `with_db`, `on_db`, `open`,
  `temp` and `temp_with_db`. No test changed what it asserts; 184 test files, 41837 lines
  before, 40453 after.

### Fixed

- **A new folder (F7) waited behind copies** (RC-010-14), on the owner's report that F7 did
  nothing while a large copy or move ran, unless the job was put into the background and moved to
  the front of the queue: `ops.mkdir` went into the default list and waited in the drive's lane.
  It now runs at once, outside the lists, as OK runs a copy, move or delete; F2 in the delete
  dialog still queues. Test `mkdir_does_not_wait_behind_a_copy_in_the_lane`; queue tests that used
  a new folder as a waiting job use a copy instead.

- **The active panel's accent border was hidden at the top**, on the owner's report: the path
  bar's own background lay flush on the card's 1 px border and covered it there and at the sides
  beside it; only a trace of colour showed at the rounded corners. The card now keeps its content
  1 px inside the border (`app/view.rs`).

- **Alt with a letter in a terminal opened a menu on Windows** (RC-080-18), on the owner's report
  that Alt+V - Claude Code's image paste on Windows - opened View while a terminal had the
  keyboard (Alt+F opened Files). The app had already told the Win32 bar that Alt's letters were
  the terminal's, and the bar's own Alt handling held back, but a menu still opened by its letter.
  The window's subclass now stops `WM_SYSCOMMAND`/`SC_KEYMENU` with a letter the bar may not take,
  wherever it comes from; Alt alone still opens the bar. Tests that the look and the drawn bar
  leave Alt's letters to a terminal.

- **A forwarding `rcommander mcp` ends with rCommander** (RC-000-05; owner, 2026-10-25: two
  `rcommander.exe mcp` started by the Claude app stayed after rCommander was closed and kept
  `rcommander.exe` in use, so a new build could not be copied over it). rmcp's HTTP client does
  not notice an instance that went away, so `proxy_io` waited for the client alone; it now probes
  the instance every 3 s (`/health`, as at the start) and ends after two misses in a row. It
  could reach nothing anyway: a restarted rCommander has a new port and token. The agent
  reconnects once rCommander runs again.

- **The Windows zip's `VERSION.txt` names rCommander's version** (owner, 2026-10-25).
  `scripts/package-windows.sh` read each bundled plugin's version into `version`, so the file
  said the last plugin's (0.1.2) instead of rCommander's; the loop now uses `plugin_version`, as
  `scripts/package-linux.sh` does. The program, its About and the zip name were never affected.
- **The settings' scroll bar stands at the window's right edge** (owner, 2026-10-22). A page of
  plain settings (Panels and lists, among others) and the About tab sized their scroll area to
  the widest line, so the bar stood in the middle of a wide window; the scroll area now fills the
  width, as the shortcut and host-key tables do.
- **`rc-plugin-host` builds on its own** (owner, 2026-10-22). zip's `deflate-flate2` names no
  backend for flate2, so `cargo test -p rc-plugin-host` failed in flate2 ("You need to choose a
  zlib backend"); the whole workspace built only because rc-ops and rc-vfs bring flate2 with
  `rust_backend`. rc-plugin-host now takes the workspace's flate2 too: miniz_oxide as before, no
  new crate. Alone: 164 tests run, 164 passed.

- **A lost graphics device no longer floods the database; rCommander offers a restart**
  (RC-010-11; owner, 2026-10-22: dialogs took long to open and close with 0.3.0). When the
  graphics driver lost its device, iced 0.14 logged "Error Other when presenting surface." on
  every frame and drew again at once: 15 000 error lines a second, 42.8 million rows and a
  13 GB `rcommander.db` in one evening, and a retention sweep that read the whole table per
  batch held the writer for hours at every start. Now the error log drops a line that repeats
  the one before it and sweeps after every 5 000 stored lines; every delete of the sweep walks
  an index and stops after its batch (no `COUNT(*)`, no `SCAN`); free pages go back in
  `incremental_vacuum` chunks of 2 048 with the writer released between two, also when the
  sweep deleted nothing (the owner's file: 3 million free pages, 13 GB to 4.5 MB). A storm of
  100 failed presents within a second asks in the system's message box whether to restart;
  yes stores tabs and places as a quit does and starts the program again. Setting
  `appearance.gpu_loss_notice` (Appearance, on); `rc_db::install_diagnostics_with` takes the
  window's watch as an extra layer.

- **DOS art without gaps between its lines** (RC-020-11; owner, 2026-10-20: "beim nfo viewer sind
  irgendwie ... zeilenabstände wohl zu groß"). DOS text (CP437 in the text view) drew every line
  1.4 times the font size, so the block characters of an .nfo stood apart. Its lines are now as
  tall as the viewer font's full block (U+2588, measured from the font when the settings are
  read), floored so the blocks touch; other text keeps its spacing. Setting
  `viewer.dos_tight_lines` (Appearance, on).

- **A very large picture opens in the viewer, scaled down** (RC-020-07; owner, 2026-10-19). A
  5360 x 32667 JPEG (175 million pixels) was refused as too large, while Total Commander showed
  it. The image view now allows up to 256 million pixels (was 64) and scales a picture with more
  than `viewer.picture_megapixels` (Settings, Appearance; 4 to 256, 32 by default) down before
  it reaches the window, in its decoded colour type so the full picture is never held twice;
  zoom and the status line keep the picture's own size.
- **Names sort as in Total Commander, hyphens included** (RC-010-02; owner, 2026-10-19). The
  hyphen and the apostrophe ranked last among the symbols, so `--- incoming ---` came after
  `$RECYCLE.BIN` and `_fix`; Total Commander, with Windows' word sort, passes over them and lets
  them decide only between names that are otherwise equal - `--- incoming ---` sorts by its
  leading blank, first. `sort::natural_cmp` now compares without them first and with them, last
  of all characters, after.
- **A waiting job of an operation confirmed with OK ends at once when cancelled** (RC-010-14).
  The jobs of such a batch ran in one loop, one after the other, so a job cancelled while it
  waited ended only when its turn came, after the ones before it. Each batch run at once now
  waits in a lane of its own with one place (`rc-ops` `Batch::turns`): a cancelled waiting job
  ends at once, a paused one lets the ones behind it go first, and resuming it starts it when
  the place is free.
- **A network drive mapped with *Reconnect at sign-in* shows and opens without Total Commander
  first** (RC-010-16). Windows connects such a drive only on its first use - Explorer and Total
  Commander ask it to (`WNetRestoreSingleConnectionW`) - so until then its letter was missing
  from `GetLogicalDrives` or the drive answered "not ready", and rCommander showed nothing or
  refused it. The drive bar now also lists the drives Windows remembers (`WNetOpenEnumW`,
  `RESOURCE_REMEMBERED`), a letter without a kind that has a remembered folder counts as a
  network drive, and `panel.change_drive` connects a network drive that answered "not ready"
  and asks it again; Windows asks for credentials it does not have.
- **In the drive menu a folder's servers stand indented under the folder's heading**
  (RC-010-05). The heading (`SSH & FTP / SWP`) stood in by 16 px while its servers stood at the
  menu's edge, so they looked like part of the folder above. The heading now lines up with the
  group headings, and a server in a folder stands in by 16 px.
- **A drive that does not answer and an MCP question nobody answered show their own messages**
  (RC-080-12). Both errors had the code `timed_out`, and `locales/en.json` held
  `error.timed_out` twice, so the window showed one text for both. A drive or share that times
  out now answers `drive_timed_out` (`rc-vfs` `VfsError::TimedOut`), with its own key
  `error.drive_timed_out`; the MCP question keeps `timed_out`. The repo lint `i18n_keys`
  rejects a key given twice in `en.json`, which a JSON map would keep only once.
- **A cancelled FTP download no longer costs the connection a transfer slot** (RC-080-14). On
  a server with a session limit such as pure-ftpd's "2 users (the maximum)", the login right
  after a cancelled download was refused while the server still counted the closed session;
  twice in a row, the pool gave up seats the server has and the next transfer waited for another
  one to end. While the pool holds fewer sessions than the server held for it before, a refused
  login is tried again after 0.25, 0.5, 1 and 2 s (`rc-remote` `ftp/pool/seats.rs`). Found by
  the live suite against pure-ftpd 1.0.50.
- **The live FTPS certificate change runs on pure-ftpd and ProFTPD** (RC-080-14): the test
  runner gets the server's capabilities to write the new certificate, and `recert.sh` waits
  until ProFTPD's old master is gone before it looks at the port.
- **Marked rows and the active path keep the chosen font** (RC-010-17). Both were drawn
  semibold; a list font without a semibold face then fell back to another font and the text
  jumped when a panel became active or a row was marked. Now only their colour changes (the
  accent), as in Total Commander. Owner, Windows report 2026-10-18.
- **The file list's scroll bar can be grabbed** (RC-010-23). The thumb was drawn only; it now
  drags as in Windows and Total Commander: the list follows live until the button is released,
  also with the pointer off the bar, and a click on the track above or below pages a screen. The
  thumb is stronger under the pointer and while held (`theme::thumb_fill`); the brief view moves
  by whole columns. A small widget (`app/file_list/scrollbar.rs`) sends the first row through
  `Pane::scroll_to`, the pane's position the wheel and the keys move too. Owner, Windows test
  2026-10-18.
- **OK runs a copy, move or delete at once; only F2 queues it** (RC-010-15, owner 2026-10-18: a
  delete went into the queue without F2). As in Total Commander, confirming the F5, F6 or delete
  dialog runs the job at once in the progress window - in no lane and in none of the queue's
  lists (`rc_ops::AT_ONCE`), also while queued jobs write to the same place; the jobs of one
  operation still run one after the other. Only F2 puts it into the chosen queue list, and the
  delete dialogs now have F2 and the list choice as F5 and F6 have. `ops.copy_to`, `ops.move_to`
  and `ops.delete` take `queue` (`ops.delete` newly); `None` is at once. Pause all and Resume
  all leave jobs run at once alone. MCP's `ops_copy`, `ops_move` and `ops_delete` stay jobs of
  the queue. No new command.
- **The dark menu bar is opaque again** (RC-080-18). On the newest Windows 11 the bar was fully
  see-through in the dark look: muda paints it with GDI, which leaves each pixel's alpha at 0.
  muda now paints into a buffered-paint DIB whose alpha is set to 255 before it reaches the
  window (`platform/windows/menu_bar.rs`). The environment variable `RC_MENU_BAR_THEME`
  (`opaque`, `muda`, `system`, `light`, `nosubclass`) turns the parts off one at a time for
  diagnosis. Owner, Windows report 2026-10-18.
- **Names sort as in Windows and Total Commander** (RC-010-02). Symbols and punctuation (`_`, `$`,
  `[`, ...) now come before digits and digits before letters, so `_drafts` stands before `2024`;
  before, `_` sorted after the digits by its character code. Owner, Windows test 2026-10-18.
- **A new terminal on a server panel opens without the shell picker** (RC-060-03). Ctrl+Shift+Ö
  (or the session bar's "+") on an SFTP panel offered the local shells (PowerShell, cmd, WSL),
  though the panel's terminal is always a shell on its server; it now opens that SSH shell in
  the panel's folder at once. Owner, Windows test 2026-10-18.
- **A connection goes on after the master password** (RC-050-03). Opening a server whose
  password sits in the locked vault asked for the master password and then did nothing; the
  connection had to be started again. The command the locked vault refused (a window job:
  manager Enter, Terminal, the drive bar, a server panel's terminal; the manager's Connect and
  Test) now runs once more after a successful unlock (`Message::VaultRefused`,
  `AfterVault::Retry`); Escape or a wrong password runs nothing. Owner, Windows test 2026-10-18.
- **A copy to or from a server goes on after the master password** (RC-050-03). F5 or F6 into
  or out of a server whose password sits in the locked vault (also server to server) asked for
  the master password and then dropped the copy. The refused job is now submitted once more
  after a successful unlock (`Submitted::refused`, `Retry::Ops`); Escape drops it.
- **A long branch view no longer floods the panel with updates** (RC-020-03). Ctrl+B paced its
  updates from the start of the last one, so a sort slower than the interval (a debug build)
  ran them back to back; the interval now counts from the end of the last update, as the panel
  listing's has since wave 15.
- **The checksum dialog says at once why a file name will not do** (RC-020-05). A name with a
  folder in it (`sub\sums.sha256`) was refused only after Create, as a failed job with a generic
  message. The name stays a plain file name on every panel - the checksum file lies in the
  folder of the files it lists, and its check reads `\` as a separator - but the dialog now
  checks it with the job's own rule (`rc_checksum::plain_name`), shows the reason under the field
  and keeps Create disabled.
- **A checksum file made for a folder with one file checks out** (RC-020-05). With no name given
  (an MCP call, an emptied field), a single selected folder holding one file got its checksum
  file inside that folder (`docs/a.txt.sha256`) while the line named `docs/a.txt`, so the check
  looked for `docs/docs/a.txt`. Such a folder now gets `checksums.<ext>` beside it, as any folder
  does and as the dialog already proposed; `<file>.<ext>` is kept for one selected file.

- **An SSH server that goes away is handled at once** (RC-060-01, RC-080-04, live tests
  against OpenSSH in Docker). An SFTP panel's backend watches its session
  (`SftpVfs::ending_with`): the first listing after a loss the keepalive or the server announced
  connects again instead of answering `connection_lost` once more, and a listing whose session
  the server ends fails at once with `connection_lost` instead of `sftp_timeout` after 30 s.
- **A transfer paused after a lost connection says why** (RC-080-04). While it waits to be
  resumed, the lost connection is among the job's failures (file, code, message); it goes once
  the job is resumed.
- **A long server listing completes in a debug build** (RC-060-02). The panel's next showing
  of the arrived entries is paced from the end of the last one, so a slow sort no longer runs
  them back to back, one block apart (100 000 entries never completed; now 6.5 s).
- **An FTP connection the server dropped while idle, and servers with few sessions**
  (RC-070-03, live tests against vsftpd, pure-ftpd and ProFTPD). An idle pooled connection the
  server closed is seen on its socket before reuse and replaced, instead of failing the next
  step with "connection closed before the end of the response". A login refused as one session
  too many (`421`, ProFTPD's `530 ... maximum number`) lowers the pool's limit for that server
  and the call waits for a free connection; only a server that takes no session at all reports
  `ftp_too_many_sessions`.
- **F5 from an FTP or SFTP panel into a drive or a share** (owner's report 2026-10-18). A target
  with a drive letter or a share (`D:\`, `\\nas\share`) typed or offered in the copy dialog
  of a server panel is a place on this machine; it was taken as a server path of that name and
  failed with "This path is not valid here" (`resolve_path`, as archives already did).
- **A full tab row is no longer cut off** (RC-010-21). A panel's folder tabs that do not fit its
  width show as many as fit, the active tab always among them (the row moves along with it), and
  `»` after them lists every tab with its full path and lock mark; picking one shows it. The
  widths follow the list font (`app/tabs/overflow.rs`, `visible_range`).
- **No SMB login to a server's or an agent's share** (RC-080-10). A shell on an SSH server never
  moves the local panel any more, and a folder on a network share in an OSC 7 or OSC 9;9 report
  is dropped from every terminal (WSL shares pass), so one line of a server's output cannot make
  Windows send the person's NTLM hash. Every MCP tool refuses a path argument on another
  machine's share - and `settings_set` a start folder there - with `network_path`, unless a
  network drive the person mapped reaches it (`rc_vfs::network_path`, `rc-mcp/src/unc.rs`).
- **MCP writes stay out of rCommander's data, `.ssh` and autostart; a restore file is checked
  before it is swapped in** (RC-080-09, findings 1 and 4 of RC-080-03). Every MCP write tool -
  copy, move, mkdir, pack, unpack, checksum files, split, combine, attributes, comments, links,
  multi-rename, synchronization - refuses with `protected_target` a place in the data folder,
  under rCommander's own file names, in any `.ssh` folder, in an autostart folder or on a shell's
  start-up file, also for what lands below a harmless target (`rc-mcp/src/guard_write.rs`). The
  start swaps in `rcommander.db.restore` only with the BLAKE3 digest the window's restore stored
  inside the current database, and after the restore check again; anything else is set aside as `rcommander.db.restore-rejected`
  and the database stays (`restore_rejected`). The engine's read guard knows a renamed copy of
  the database by its content.
- **Vault lock and password change hardened** (RC-080-11). Only the person's own use defers the
  idle lock - a secret an agent reads over MCP no longer keeps the vault open - and the new
  protected setting `vault.max_unlocked_hours` (8, `0` none) locks it that long after the unlock
  however busy it is. Windows' session lock (Win+L) and sleep or hibernation lock the vault
  (`vault.lock_on_session_lock`, on, protected; a hidden window in `rc-engine`'s
  `session_lock/windows.rs`). The MCP mask keeps each secret as its length and a keyed hash
  (per-process key, at most 1024) instead of its value and keeps masking after the lock, so a
  password still on an SSH screen does not leave through `terminal_read_screen`. A second
  rCommander on the same database whose key went stale after a password change elsewhere is
  refused the write in the write's own transaction (`vault_changed`) and locks, instead of
  storing a secret that never opens again. The database runs with `secure_delete` and truncates
  its WAL after a password change, so old ciphertexts, salt and verifier leave the file.
- **An FTP server whose login test passes opens in a panel** (owner's Windows report on
  development 2cf4812). A server that refuses `EPSV` (listed in `FEAT` or not, or any server
  over IPv6) or the `-a` of `LIST -a` showed "This is not supported here." on opening, because
  the listing's data connection failed with `500`. Passive data connections are now opened by
  `rc-remote` itself (`EPSV`, then `PASV`, or the reverse; the working one is kept per server),
  `LIST -a` falls back to `LIST`, and a command a server does not implement is named in the
  error (`ftp_unsupported_passive`, `ftp_unsupported_retr`, ...; never with its argument).
- **`.zst` decompression bomb** (RC-080-13). `ruzstd` 0.9.1 (RUSTSEC-2026-0344): a small crafted
  `.zst` or `.tar.zst` no longer exhausts memory when it is opened, listed, tested or unpacked;
  `cargo deny --offline check` passes (advisories, bans, licences, sources). A test writes the
  bomb - a frame asking for a 2 GiB window - byte by byte and sees it refused at once.
- **MCP questions, guards and remote trust hardened** (RC-080-12, the remaining findings of
  RC-080-03). MCP: a question names the entry `file_open` really opens and shows the panel's
  names spelled out; a value longer than a question shows is refused before anyone is asked;
  `wcx_ftp.ini` is refused to every reading tool (the Total Commander import still reads it);
  `rcommander mcp`'s probe proves the token with a keyed hash instead of sending it; lowering a
  retention and deleting a multi-rename preset are destructive; an answer the mask cannot walk
  fails closed; `hostkeys.remove` is GUI only (no `hostkeys_remove` tool) and
  `import.total_commander` is a write. Engine: a login script that sends a secret holds its
  connection's endpoint like a stored secret; under MCP an ssh_config `Include` stays inside
  `.ssh`, every config file is capped at 1 MiB. Remote: names a copy gives a local Windows folder
  (top-level sources and sync rows too) and names out of an archive pass unpacking's strict
  check, which now refuses direction characters such as U+202E; archives list only permission
  bits; an unknown key of another type for a known host says so in the dialog and stored key
  types lead the key exchange; `send_secret` must follow a `wait_for`; a plain-FTP session warns
  in the status bar; key-file KDF parameters are bounded; a `@revoked` key is imported from no
  line; part files are created anew, never truncated through a link.
- **A terminal on a WSL folder is that distribution's shell; Alt+F9 and Alt+F5 show their
  work** (owner's Windows test of wave 4, RC-040-02, RC-040-03, RC-030-03). Ctrl+Ö,
  `panel.open_terminal_here` and `terminal.open` without a shell on a panel in
  `\\wsl.localhost\<distro>\...` or `\\wsl$\<distro>\...` start `wsl.exe -d <distro> --cd
  <linux path>` instead of the default local shell (`rc_term::choose_shell`); a shell picked in
  the picker still wins. The unpack and pack dialogs submit their job as a copy does: progress,
  conflict and error questions, failures in the status line, both panels read again - before, the
  job ran unseen, a question waited for nobody and the unpacked files never showed.
- **Quick search with AltGr and a clean connection manager layout** (Windows test 2026-10-18,
  RC-010-08, RC-050-04). AltGr with a letter it types nothing for is Ctrl+Alt with it, as on
  Windows and in Total Commander, so it starts the quick search on a German layout; a character
  AltGr types (`@`) still goes into the command line. The connection manager takes the window's
  height, so a form scrolls only in a window too small for it; Test connection and Save sit with
  Close in one bottom row; the tree's list fills its column and its buttons wrap onto a second
  row instead of running into the form.
- **Terminals stay on their own system; keyboard lists scroll** (owner's Windows test of wave 5,
  RC-040-03, RC-040-04, RC-010-05, RC-010-03). The
  terminal toggle shows a panel's shell again only in a folder of its system and otherwise opens
  a fitting one beside it; the cwd sync never sends a local shell into a WSL share or a WSL shell
  out of its distribution's share and says why in the status line. The drive menu, the folder
  history, the hotlist, the command line's Alt+F8 list and the connection manager's tree keep
  their cursor in view.
- **Large dialogs use the window's size** (Windows test 2026-10-18, RC-050-04, RC-050-09). The
  connection manager and its import pages, multi-rename, find files, the queue window, the
  checksum results, synchronisation and compare fill the window but for a margin
  (`theme::large_dialog`); the multi-rename table and the find-files hit list show as many rows as
  fit. The import pages (Total Commander, ssh config) show one-line table rows with proportional
  columns, cut at the column with the whole value in a tooltip, a short password status, the list
  over the remaining height and one bottom row of options and buttons; the manager's import
  buttons are shorter ("Import ssh config...", "Import TC...").
- **Tab moves between the fields of a dialog** (Windows test 2026-10-18, RC-050-03, RC-010-09).
  In the master-password prompt Tab did nothing; now Tab and Shift+Tab walk the text fields of
  the dialog on top - the master password and its repeat, quick connect, the settings, find
  files, the login-script editor and the import pages - never into the panels or a dialog
  beneath (`app/field_walk.rs`). Enter in the settings is OK, as in Total Commander. The
  archive, checksum, properties, copy/move/new-folder and sync dialogs walk their fields too
  (RC-080-05).
- **The connection tree's rows are one line** (Windows test 2026-10-18, RC-050-04). Name and
  host sit in columns, cut with the whole value in a tooltip; a narrow list shows the names
  alone; the tree and the form share the manager's width.
- **Total Commander's connection folders** (RC-050-09). A `|` in a `wcx_ftp.ini` connection's
  name now puts it into folders, as Total Commander keeps them; a backslash stays in the name.
- **F5/F6 into an SFTP panel** (RC-060-05). The dialog offered the other panel's bare path,
  which the engine read on the source's backend: a copy from a local panel into an SFTP panel
  went to a local folder of that name. It now offers `sftp://<connection>/<path>`.
- **Temporary copies of files opened from archives are cleaned up** (follow-up of wave 5,
  RC-030-02). The read-only copies under `%TEMP%\rcommander\open-<pid>-<n>` go when the app
  (or `rcommander mcp`) exits; at start, those left by runs that have ended are removed. Only
  folders of exactly that name are touched, never a file, link or junction.
- **Security audit, wave 2 round 1.** MCP dispatches run under the sensitive-path guard
  (`Engine::attach_read_judge`), so the engine judges every file a command finds by itself:
  - `files_compare` refuses a key or credential file, also one picked from the panels (H1).
  - `ops_copy` and `ops_move` refuse sources that are or hold one, every entry below them judged
    (H2).
  - A content search never reads one - no hit, counted as skipped, no `withheld` count - judges
    followed links where they lead and refuses a sensitive start folder (M1).
  - A text comparison caps a file at 1,000,000 line breaks; more is not compared line by line
    (M2).
  - A copy or move rejects a listed name that is not one plain name (`../x`, `/abs`; on Windows
    `a\b`, `a:b`) with `invalid_name` instead of writing outside its target (M4).
  - A viewer window inside a key's body is masked, judged by 8 KiB around it (L1).
  - Checksum runs never hash a guarded file inside a folder or named in a checksum file, and a
    directory comparison by content never reads one (L2).
  - A key file is read only as a regular file, capped while reading; the guard judges names also
    as Windows opens them (`key.pem.`, `rcommander.db::$DATA`) (L5).
  - Logs and MCP answers redact `aws_secret_access_key`, `aws_session_token`, `github_token` and
    `refresh_token` values.
  - Stored secrets are bound to their endpoint: through MCP, `connections_update` refuses to
    change the host, port, kind or user of a connection with a stored password, key or
    passphrase, and an ssh_config import does not update such a connection
    (`endpoint_change_needs_gui`); the window still changes them (H3).
- **A copy whose target refuses the part file names the target** (RC-060-06). A target folder
  that refuses `<name>.rcpart` (read-only) or the rename of the complete part now records the
  target as the side that failed (`failure.target`), so the error card shows "On the target:"
  for it as for a write that broke off.
- **`ops.delete`, `ops.mkdir`, `files.read_text`/`read_hex` and `view.open` take server
  locations** (RC-060-05). `sftp://<connection>/<path>` and `ftp://...` were joined onto the
  panel's folder (`<panel>/sftp:/...`); these commands now locate their paths as `ops.copy` does
  and open the server's backend first. Over MCP the path read is judged by the read guard on the
  server too (`sensitive_path`), and `ops_mkdir`'s write guard judges the place on the server.
- **Ctrl+Shift+F closes an FTP connection and leaves the server** (RC-070-03).
  `connections.disconnect` only dropped the engine's references to the FTP session; its pooled control connections stayed
  open (and kept alive) while anything still held the backend, and the panel kept the server's
  listing. Now, as in Total Commander: every idle connection says `QUIT`, nothing is kept, the end
  is announced like an SSH session's, and every panel on the server - FTP or SFTP, either panel -
  goes back to the last local folder of its tab's history (else the other panel's local folder,
  else the home folder); going to the server again logs in again. A changed or deleted connection
  closes its FTP session the same way.
- **The Host keys page's table joins the focus ring** (RC-080-16). Tab now stops on the table
  of trusted keys and certificates; there the arrows select a key and Delete asks to remove it,
  as the page promised - before, the arrows only reached the table while a button had the
  keyboard. The harness test of the focus ring now walks every dialog kind (file operations,
  their questions and progress window, multi-rename, properties, archives, compare and
  synchronize, checksums, the queue window, the database, the hotlist editor, the network drive
  dialogs, the fetch question, the host-key, certificate and MCP questions, the login-script
  editor, "Run command", every settings page, the master password and the three imports).
- **The ssh_config import names its WSL buttons and takes a WSL distribution's keys into the
  vault** (RC-050-06). The buttons that fill in a distribution's `config` showed no text on
  Windows, where the root of a share (`\\wsl.localhost\<distro>\`) has no file name; they now
  carry the distribution's name from the drive bar. A key below a distribution's home was listed
  as `\\?\UNC\wsl$\<distro>\...` - the home was taken from the canonical path - and "Key into the
  vault" refused it as a network share; the home now loses the verbatim prefix
  (`import::ssh_config_path::plain_wsl`), so the key reads `\\wsl$\<distro>\...` and is taken.
  Other shares and verbatim paths stay refused.
- **The File bar of a checksum job fills** (RC-010-07). Creating or verifying checksums, split
  and combine left the progress window's *File* bar empty: their runs reported only the totals.
  `rc_checksum::Control` now names the file at work with its size and its own bytes
  (`current_file`, `file_bytes_done`, `file_bytes_total`, from 0 at each file; the source of a
  split, each part of a combine), and the checksum jobs of `rc-ops` read them into
  `Progress.current`, `file_bytes_done` and `file_bytes_total` at the queue's interval, as a copy
  does; MCP's `ops_list` carries them too.
- **Settings that cannot be stored are logged, slow file system calls leave the window's
  thread** (audit 2026-10-19). The tabs, the window and dialog places and the three histories
  log a warning with their setting key when their write fails, instead of nothing. The drag's
  temporary folder is made, swept and removed on the blocking pool (the app ends once it is
  gone), and the MCP read guard resolves links and probes for a database copy there too, so a
  network drive cannot stall the window or a runtime thread.
- **Compare reads ANSI files as Windows-1252 and UTF-16 without a mark as text** (RC-080-21).
  Bytes 0x80-0x9F showed as control characters (Latin-1) instead of the euro sign and typographic
  quotes, and a UTF-16 file without a byte order mark counted as binary and got no line diff.
  `files_compare` answers `windows1252` where it said `latin1`.
- **A refused save no longer leaves a half-saved connection** (RC-080-25). A wrong key
  passphrase, an unreadable key file, a locked vault or a missing login script after the fields
  had been stored left the connection changed - a new one even created without its secret. Now
  nothing is stored, and the message stands at its field as before.
- **Colours of the JSON, XML and YAML viewers on a file that is not valid UTF-8** (RC-100-22;
  owner, 2026-10-20). The viewers wrote the file's bytes as they were and placed the tokens on
  them, so after an invalid sequence the Lister's U+FFFD (three bytes) shifted the colours of
  the line, or the host dropped its tokens. The text now goes through `rc-plugin-text`'s decoder
  (each invalid part one U+FFFD, `as_is` and `pretty` alike) and a line's tokens are moved onto
  that text (`src/utf8.rs` in each plugin; the YAML viewer reads a line's bytes again up to its
  last token). JSON viewer 0.2.1, XML and YAML viewers 0.1.1. The CSV and batch viewers decode
  through `rc-plugin-text` too; their own tables and decoders are gone, their behaviour is the
  same.
