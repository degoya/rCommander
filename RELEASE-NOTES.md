# Release notes

What each rCommander version changes for you, in a few plain points. Every detail, for
developers too, is in [CHANGELOG.md](CHANGELOG.md).

<!--
How a section is written: "## X.Y.Z", newest first, then one to eight "- " points in English of
what a user notices: what is new, what works better, what is fixed. At most 200 characters each,
ending with a full stop. No job numbers, no paths, no code, no internals (pipeline, tests,
refactoring). No comparisons with other programs: a feature is described on its own. A version
without anything a user notices says only: Maintenance release: internal changes only, no change
in behaviour.
-->

## 0.60.0

- Please read this before you update: most of the user interface was rebuilt for this version. There may be problems that earlier versions did not have.
- Rebuilt: buttons, menus, tabs, lists, dialogs and bars now come from rCubes, a kit by the same author. Your settings, connections, keys and stored passwords stay as they are.
- You may notice: long button texts end in dots, menus without room scroll, clicks in the command palette count after a short moment, and a tab opens when you let go.
- Something wrong? Please tell us at https://github.com/degoya/rCommander/issues with your system and what you did.
- To go back: set "Install updates automatically" to Off, close rCommander and unpack 0.59.0 over the program files. It opens the same data. Themes new in 0.60 show as Fluent there.
- While you drag files, a sign shows whether they are copied or moved, and where to. Hold Shift to move them.
- Linux: dialog windows are no longer stretched on Wayland, and with Num Lock on the comma of the keypad no longer counts as Delete.
- A server or network drive that does not answer no longer blocks the other panel. New themes: Midnight, OLED black and Sand.

## 0.59.0

- Before the first start: make a backup in 0.58 with "Back up the database". 0.59 converts the database when it first starts, and 0.58 cannot open it after that.
- Questions no longer take a double click for an answer. Clicks and touches count after a short moment; the keys work at once. Enter goes back before packing over an archive.
- Trust a new server once, and the connection goes on by itself. You no longer have to open it a second time.
- On a server, the right-click menu offers "Delete permanently" and asks first. The menu Net is now called Server, and the View menu has submenus.
- New, and off by default: an easy view with fewer bars and short menus. Switch it on in the View menu. Your settings stay as they are, and every key still works.
- A new connection needs only its server, user and password; the rest waits under "More details". "Save and open" takes you there in one step.
- New, and off by default: your system's keychain can open the vault after the start. The settings say what this means for your safety; your master password stays valid.
- The keychain on macOS and on Linux desktops is tested with simulated systems only so far. If it does not answer, rCommander asks for the master password as before.

## 0.58.0

- Windows: drag whole mails from Outlook into a panel, or paste them with Ctrl+V. Each becomes a .msg file named by its subject.
- Windows: files you drag out of a ZIP of your own are no longer treated as downloaded, if Windows says where they come from.

## 0.57.0

- Windows: drag files and folders out of a ZIP file open in the Explorer into a panel, or paste them with Ctrl+V. Attachments from a mail program work the same way.
- The status bar counts such files while they arrive, and you can go on working. Escape cancels; no half file is left behind.

## 0.56.0

- The questions during copying and moving work with the arrow keys: move to an answer, press Enter. An arrow you were still holding for the file list moves nothing there.
- Counted folder sizes stay when you switch to another program and back, and a running count goes on. Ctrl+R clears them. A folder that changed loses its number.
- New: the box Also folders when you select by mask with Num+ or Num-. It is off at first and keeps your last choice. A mask like *2021*.* now finds names without a dot too.
- Unplug a USB stick or disk, and the panel goes back to the last folder on a drive that is still there. The status bar names the missing drive. Slow and network drives do not count.
- Linux and macOS: F5 and F6 from a server, an archive or a device now put files into your own folder that the other panel shows.
- The dialogs for archives, checksums, splitting and combining stop with a message when the panel has moved to another folder, as copy and move do.
- Copy, move, delete, rename and new folder stay with the folder they were started in, even if the panel changes right after OK.

## 0.55.0

- Install and restart now shows at once that the update is being installed, which step is running, and that rCommander opens again by itself.
- You will see this from the next update on. While you update to 0.55.0, the version you are leaving still shows its old messages.
- If an update cannot be installed, you are told why, and the button works again.
- If you cancel the question before quitting, the waiting update is taken back at once. Before, the button stayed locked for up to a minute and a half.
- Clicking twice no longer starts the installation twice.
- The buttons on the Updates page are no longer cut off. In German, the last one was.

## 0.54.0

- New: follow a log file as it grows. Press Shift+F in the viewer and new lines appear, on your computer and on SFTP and FTP servers. Scroll up and the view stands still.
- New: search in a terminal's output with Ctrl+Shift+G, on a Mac also Cmd+F. It finds text on the screen and in the lines above it, and marks every match.
- New: files copied within one SSH server are copied by the server itself, if it can. The contents no longer go through your computer.
- Moving files to another disk of the same SSH server now works. The original is removed only when the copy is complete.
- While the vault is unlocked, its key is kept out of the page file, if your system allows it. The log says so if not.
- That covers the vault's key only. It does not cover the credentials of open connections, hibernation or crash reports.
- Each of the three new functions can be switched off in the settings.
- Changed terminal keys now also work in terminals that are already open.

## 0.53.0

- New: Set up key sign-in enters a key on your SSH server, so you sign in without the password. You see the exact line first. The key stays in the vault, your password keeps working.
- New: one speed limit for all transfers with servers, in the queue window or the settings. It works at once, also for running transfers. There is no limit until you set one.
- When a server inventory names a new address for a connection with stored passwords or keys, the automatic sync now waits for you. One click takes it over.
- An AI assistant's question about a terminal now names the panel, the shell and the server. Jump hosts of connections with stored passwords or keys are changed in the window.
- A job that hits a program error now ends as failed with a clear message, and the jobs behind it start. Before, it stayed on running.
- If the connection breaks while an archive on a server is read, you are told so. Before, it could look like a damaged archive. After reconnecting, the open archive works again.
- A phone or camera that stops answering no longer blocks a copy without an end: after 5 minutes of silence you are told so.
- Small fixes: a second Ctrl+C during a download from a server, and exports or imports that failed after setting a master password.

## 0.52.0

- New: save a search in Find files under a name and use it again with one click. The start folders are kept only if you wish. AI assistants can use your saved searches as well.
- New: SSH connections can go through a SOCKS5 or HTTP proxy, on their own or as the way to the first jump host. Without a proxy nothing changes.
- The proxy looks up the server's name. If the proxy cannot be reached, the connection fails with a clear message; it is never made directly instead.
- A proxy's password is stored encrypted like your other passwords, but it travels to the proxy unencrypted. Do not use one there that you need elsewhere.
- The help texts in the settings are shorter and start with what you need most. The details are in the handbook.
- Several help texts were wrong or unclear and are corrected, in all four languages.
- The question before quitting now says what really happens to running jobs: only some copies and moves come back at the next start, and they come back paused.

## 0.51.0

- New: folders can stay in alphabetical order while files follow the sorting you chose, dates included. Switch on Always sort folders by name under Settings > File lists > Rows. It is off at first.
- New: Ctrl+Shift+T opens the last closed tab again, at its place and with its history. Each panel remembers 20 tabs until you quit.
- Uploads to S3 storage wait when the connection breaks and are sent again. If that fails, the job pauses until you resume it. Your old file stays until the new one is complete.
- Saving a workspace tells you how many tabs it left out, such as those on plugin drives and phones.
- Installing a plugin on Windows no longer fails when a virus scanner is still looking at the new files.
- A folder no longer stays at counting when its drive is gone, and changing a tar archive refuses extreme entries as opening it does.

## 0.50.0

- New: check selected files and folders with your computer's own virus scanner. It is off until you tick Virus check under Settings > Programs > Virus check.
- Windows asks the virus protection registered there, Linux and macOS ask ClamAV. You see findings, and files that were not checked with the reason. Nothing is deleted by itself.
- "No finding" means only that your scanner reported nothing, not that a file is harmless. Test scanner shows with a harmless test file whether it works.
- Files on servers and plugin drives and in archives can be checked too. Before anything is loaded from a server or plugin drive, you see how many files there are and how much is loaded.
- If you wish, files are checked after unpacking and after copying from a server. Both are off at first. The files are there before the check ends.
- The size limit is 100 MiB a file and can be raised to 1 GiB. An AI assistant can check only files on this computer, and only while the virus check is on.
- A restore that cannot be completed keeps the latest changes of your current database, even after an earlier crash. A copy of the old one left by an interrupted restore is removed at a later start.
- Not tried on Windows 10 or 11, with other protection than Microsoft Defender, with files only in OneDrive, or with ClamAV on macOS.

## 0.49.0

- Synchronizing folders acts only on what the comparison showed: files changed since then are not deleted, and folders that could not be read are left alone. Updating is recommended.
- Restoring a database backup waits until every other rCommander window is closed. If the restore fails its last check, your old database is put back.
- Deleting duplicates asks first when no unchanged copy would stay. A move checks an older partial file in full, and packing no longer overwrites an archive that changed while the job waited.
- Security: an AI assistant may write to fewer places and its questions name the server. A plugin that uses your credentials in a new way needs your approval again. Updating is recommended.
- Escape ends the wait for a server that does not answer, a server is reached even when its first address is silent, and an SSH terminal closes even when its program hangs.
- Find results stay in the panel after you copy, move or delete some of them, and a very large queue is complete again after a restart.
- The windows for commands, button bars, workspaces, associations and login scripts ask before they drop unsaved changes. Deleting a theme or one version of a plugin asks first as well.
- The accent colour is easy to read in every built-in theme, files on S3 whose name holds the access key ID open again, and archives with extreme names or depth are refused.

## 0.48.0

- Deleting in an archive that something else changed before the deletion ran now stops and removes nothing. It could remove other entries before. Updating is recommended.
- After you change the server of an SSH connection, the next use connects to the new one. While a session was still open, files could go to the old server.
- Moving files into an archive keeps every file that changed while it was being packed, instead of deleting it.
- Quitting or installing an update asks first when the compare window has unsaved changes. They were lost without a question.
- Security: saved lists of jobs keep the settings they were saved with. Updating is recommended.
- Tabs on plugin drives and on SFTP, FTP or plugin connections come back after a restart. They stay closed until you select the tab, press Enter or click it.
- S3 storage notices when a file is replaced while you copy it. Before you install a plugin update, you see exactly which rights and files are new.
- Tested against real servers: S3 storage with Garage, not with Amazon S3 itself; FTP with vsftpd and Pure-FTPd. ProFTPD was not tested for this version.

## 0.47.0

- Find files can look for facts a plugin reads from your files, such as pictures at least 1920 pixels wide: choose a field, a comparison and a value on the Advanced tab.
- Multi-rename can put such a fact into the new name, for example a picture's width. Start renames exactly to the names you saw, or not at all.
- Synchronize directories can compare files by such a fact. A difference in it alone is shown, but nothing is copied or deleted for it unless you choose so.
- You decide which archives a packer plugin opens, by extension. The pack dialog shows the compression level only where it changes something.
- S3-compatible storage opens as a drive: connect with address, region and access key, then browse, copy, rename and delete. Large files go up in parts, and a stopped upload cleans up after itself.
- Plugins can add their own drives and kinds of connection. A plugin reaches only the address you entered and allowed, and never sees your passwords or keys.
- Secret sources can be servers: enter an address, allow it, and connections take their password from there, even with an account lent for one session.
- Security: a server whose identity changes in the middle of an SSH session is now refused. Updating is recommended.

## 0.46.0

- New columns with facts from inside your files: width, height, colour depth and megapixels of PNG, JPEG, GIF, BMP and WebP pictures. Add them to a column set and sort by them.
- Packer plugins can now write: pack with their format, add files to such an archive and delete from it. The old archive stays until the new one has been checked.
- cpio archives open like a folder and can be unpacked, tested, packed and changed.
- Security: jobs started by an AI assistant now check every target while they run, not only when they are requested. Updating is recommended.
- Security: on Windows, rCommander loads system libraries from the Windows system folder only. Updating is recommended.

## 0.45.0

- Find files also looks into the archives an installed packer plugin reads, by name and by content.
- Test connection names the key exchange an SSH or FTPS server negotiated. A post-quantum one is preferred; servers without it are still reached.
- Starting a very large batch of transfers is much quicker.
- Security: the rules for what an AI assistant may write to are stricter. Updating is recommended.
- Security: on Windows, rCommander looks for system libraries in fewer places. Updating is recommended.

## 0.44.0

- Moving a file onto itself through a second connection, a link or another drive letter no longer deletes it; the job names it and leaves it in place.
- Copying, moving or deleting thousands of selected files starts much sooner and no longer freezes the window.
- Changes to server files that you kept when quitting are no longer lost after a logout on Linux or when the disk is full.
- A mirror no longer deletes what stands opposite a link, and adding to an archive replaces only the entry of exactly that name.
- Taking back an update keeps the database even when the disk is full, and a second window no longer takes back an update that just started.
- The Tab key stays in the question about an existing file, and a second window no longer shows the first one's transfers as paused.
- Security: an AI assistant now needs your consent before it saves a connection to a new server, and the rules for protected places are stricter.
- Security: the Git marks in the file lists are read more carefully in folders from other people. Updating is recommended.

## 0.43.0

- Ctrl+Ö in an SSH terminal shows the files of that server, in the folder the shell is in, and goes back to the same running shell.
- Show and change a server's files as root through sudo: an option per SSH connection, off by default, with a red shield on the tab.
- A second server opened over a running SSH terminal comes up in a new tab, and the first session keeps running.
- A connection that logs in with a key or an agent can keep a password for its login script or sudo, and rCommander asks for it when it is missing.
- The settings are split into tabs that stay where you left them, and a search finds any setting and shows it. The start workspace is picked by name.
- The login script editor shows patterns and secrets in full width, and its buttons wrap in a narrow window.
- Choose WinMerge, Beyond Compare, Araxis Merge, FileMerge or Kaleidoscope as the compare program from a list, without typing a path.
- Start rCommander with one or two folders or files, from a terminal, a shortcut or the Send to menu, and it shows them.

## 0.42.0

- A new setting adds extra height to the rows of the file lists, for an airier list without a larger font.
- A new setting adds an inspector under the preview column: name, size, dates, owner and permissions of the file shown, in two sections that fold.
- A new built-in theme, Slate: grey lists on a dark window or white lists on pale grey, with a strong blue cursor and matching terminal colours.
- Menus are as wide as their text, so a long entry no longer runs into its shortcut, and a menu at the window's right edge moves left.
- Long names in the drive menu and in the tab lists end in an ellipsis, with the full name in a tooltip.
- On Windows, cmd or powershell typed into the command line, or started by an own button or command, stays open, also right after an update.
- A question during a copy, such as whether to overwrite a file, always opens in front of the progress window and has the keyboard.

## 0.41.0

- A new setting turns the path bar into breadcrumbs: each folder is a button, and a line below shows the folder's item count and the free space.
- With sections on in the favorites column, a click on a heading folds the section, and a heading held for a moment can be dragged to another place.
- A network share in the favorites column has a Disconnect button; on Windows it opens the disconnect dialog with that share chosen.
- A connection set to open as a terminal now opens a terminal from the drive bar, the drive menu, the favorites column and with Enter in the connection manager.
- Connections created from a server inventory for SSH hosts are set to Terminal and now open that way; set Opens as to Files in a connection to see its files instead.
- Installing with Homebrew on macOS no longer prints a deprecation warning.
- A downloaded update now installs at the first click on Install and restart and when you quit, also when rCommander has been running for more than ten minutes.

## 0.40.0

- The thumbnails view fills up to four times faster on a computer with many cores: the tiles on screen come first, and more pictures are prepared at once.
- Type a location as file:///home/you/notes (or file:///C:/Data on Windows) to reach a folder on your computer from inside an archive or from a server panel.
- Plugins can add archive formats: an archive in such a format opens like a folder, and its files can be viewed, copied out, unpacked and tested.
- A new setting lists your standard folders, such as Home, Desktop, Documents and Downloads, above the drives in the favorites column and in the drive menu.
- A second new setting groups the favorites column into Favorites, Devices, Connections and Shares, with plain names for volumes and the free space of each share.

## 0.39.0

- Opening a folder with hundreds of thousands of files no longer pauses the window while the last entries arrive.
- Finding duplicates by size is about four times faster in large folders.
- The JSON, SQL and CSV viewers open files up to 256 MiB; before, a large file could end with an error instead of opening.
- Resume in the transfer queue now resumes every selected job: after Ctrl+A in a paused queue all jobs run again, one after the other, not only the first.
- If changing an archive was interrupted, the next change to the same archive removes the temporary file left behind.
- Clearer English throughout: error messages and setting help were rewritten, and every settings path reads "Settings, <page>".

## 0.38.0

- Two optional columns beside the panels: your drives, devices, WSL and servers as a list on the left, and Quick View docked on the right, following the active panel. Show them in Settings or the View menu.
- Dialog windows sized to their content no longer show a scroll bar that went away when the window was a pixel larger, and the lists in the connection manager, workspaces and other windows keep a closed frame.

## 0.37.0

- Dialog windows open as large as their content needs, so forms no longer show scroll bars where the screen has room; lists inside them scroll.
- Settings, Plugins: revoke a signing key you confirmed or withdraw a plugin version; no document opens with it again, it stays listed with the reason and does not load again; a document already open keeps going until you close it.
- The arrow keys wrap around in every menu: Down on the last entry goes to the first, Up on the first to the last, skipping greyed-out entries.
- AI agents can no longer switch the terminal's clipboard and paste-image settings, and an agent's request that names a network share, even as a file name, is refused; an agent reads files on a network share only through a drive letter you mapped.
- A damaged or crafted 7z archive that claims a huge header is rejected as damaged instead of filling memory.
- When a target refuses a file's time stamp or permissions, the job says so once; a lost time stamp or internet mark no longer counts as a failed file.
- Settings, Themes says when the stored WSL theme list cannot be read, before a new pick replaces it.
- Faster with many files: copying small files to or from an SFTP server needs fewer requests, deleting there removes up to 16 files at once, unpacking an archive looks at each target once and reads in larger blocks, and sorting a folder of 10,000 entries or more no longer holds up the window.

## 0.36.0

- The SVG viewer draws gradients and masks in linear colour, honours a path's declared length and symbol sizes, and draws filters faster.
- The PDF viewer copes better with damaged files and no longer crashes on deeply nested drawing instructions.
- Testing a connection in the connection manager now shows a turning circle and a note while the test runs, until the server answers.
- In the multi-rename dialog the labels no longer cover their fields in German and other languages with longer words.
- The workspaces window opens larger, so a workspace fits without scrolling, and on Windows no dialog window opens taller or wider than the screen.

## 0.35.0

- Sorted by size, folders whose size you counted with Alt+Shift+Enter or Space move to their place by that size as soon as it is known.
- The new folder and delete windows are only as high as their content, without empty space under the buttons.
- A file with a very long name (close to 255 bytes) now copies to, from and between disks and servers.
- An FTP upload no longer replaces a file another client put at the same place during the transfer.

## 0.34.0

- New Code Mode for AI agents (off by default): an agent can send one small program that reads many folders and returns only the answer.
- F7 on a file offers its name without the extension as the new folder's name; a setting keeps the extension.
- Renaming in the list and the copy, move and delete dialogs no longer act on another folder when the panel changes folder while they are open.
- On Windows, a link or junction deleted to the recycle bin goes there itself, never its target, and long non-Latin file names copy and unpack.
- A move resumed after a restart keeps its source when a different file of the same size already sits at the target.
- A silent SSH server no longer keeps a terminal, a file panel or a forwarding waiting forever; it gives up after 30 seconds.
- SFTP servers on Windows open in their home folder from a Windows client.
- AI agents connected over MCP can no longer write a selection list into protected places or open network shares named in a list file.

## 0.33.0

- You can change your master password in Settings › Vault or from the command palette. Stored passwords and keys are re-encrypted; older backups still open with the old password.
- The one-time code for a two-factor SSH login can come from a password manager entry, such as Bitwarden, instead of a seed stored in rCommander.
- Every setting in the settings window now has an underlined letter: hold Alt and press it to switch an option or jump into its field.

## 0.32.0

- RAR archives open like a folder: browse, view and copy out with an installed WinRAR or UnRAR, found by itself or chosen in Settings › Programs. RAR archives are read-only.
- Ctrl+F12 opens a file filter dialog: type a mask or pick one of your saved filters, and save, rename or delete filters there.
- Deleting a folder now says how many entries the ignore list hides inside it; “Add selected” puts the panel's selection on the ignore list.
- When installing updates by themselves is not possible, the setting says why.
- Help texts in the settings describe each feature on its own.

## 0.31.0

- Each folder tab now keeps its own terminals: clicking another tab shows that tab's files or its own shell, so several SSH sessions can sit in tabs side by side.
- Closing a tab ends the terminals that run in it; a new tab always starts on its files.
- The media viewer also shows Lyrics3 tags of MP3 files and reads some damaged FLAC and AAC files it gave up on before.

## 0.30.0

- Click the name of the file under the cursor once more, slowly, and it opens for renaming in the list, as in Total Commander. A quick double-click still opens it; Settings › Folders switches it off.

## 0.29.0

- Maintenance release: a newer SSH library with its security fixes and updated plugin building blocks, no change in behaviour.

## 0.28.1

- Maintenance release: updated libraries and build tools, no change in behaviour.

## 0.28.0

- The inactive panel's cursor row no longer has a frame, so the active side stands out again. For low vision, Settings › Lists brings the frame back; the theme editor sets its colour.

## 0.27.0

- Settings › Plugins: “Remove old versions…” removes every plugin version that is not running or does not verify at once, after listing what goes. The running version, one under test and an update waiting for the next start stay.

## 0.26.1

- Maintenance release: internal changes only, no change in behaviour.

## 0.26.0

- Files unpacked from downloaded archives, copied from downloads or fetched from servers keep Windows' download mark, so SmartScreen and Office's Protected View still warn about them.
- Large copies and moves between local drives are faster through the system's own copy; inside one network share the server copies by itself. Progress, pause and cancel work as before.
- rCommander follows Windows' high contrast colours and text size, and uses the Windows menu bar while a screen reader runs. Fields now carry visible captions, not only grey hints.
- Names with umlauts and accents sort as in Explorer. Numbers, sizes and dates follow your language, counts read right in every language, and many texts were reworded to be clearer.
- The window no longer waits for a start folder or tabs on an unreachable share, large folders show their first rows at once, and thumbnails of big photos appear much faster.
- AI agents now have to ask before saving a connection to a new server or copying anything onto a server, and a call with wrong arguments is refused before any question.
- Unpacking is safer: on Windows a name Windows cannot store gets a safe name as in 7-Zip, unpacking stops at 64 GiB and checks the free space first, and hidden characters in names show as codes.
- Programs on an SSH server may set the clipboard only when you allow it. The dark looks show errors readably, and About shows the copyright and every library's licence text.

## 0.25.1

- rCommander now starts faster after the update to 0.25. The bundled plugins are no longer prepared anew at every start.
- Bundled plugins rebuilt with a new rCommander version now replace the installed ones, so their fixes reach you.
- The window title now reads "made with ♥ by Alexander Herling / DEGOYA.digital".

## 0.25.0

- rCommander starts faster: the plugins are no longer prepared anew at every start, only after they or rCommander were updated.
- The first file you open in Lister or Quick View no longer pauses while the viewer plugins load; a setting on the Plugins page turns this off.
- SFTP connections cope better with unusual servers: an unknown status code or extended file attributes no longer break a session or a folder listing.
- Updated libraries with their latest fixes.

## 0.24.3

- On Windows a panel now notices when the folder it shows is deleted, and reads the folder again when Windows drops change notices, as it already did on Linux.
- Updated components for folder watching, FTP and FTPS connections, plugins and SSH connections, with their latest fixes.

## 0.24.2

- Every open SFTP, FTP or FTPS connection gets its own button in the drive bar: a click takes you back to the folder you left, a right click disconnects it. A setting turns the buttons off.
- After you allow a plain FTP login or accept a server's certificate, the connection opens right away in the same panel, without an error first and without connecting again.
- On macOS you can now map and disconnect network shares; macOS asks for the user name and password itself and can keep them in the keychain, rCommander never sees them.
- Almost every dialog button now shows an icon before its label; a setting switches the icons off.
- The symbols on the button bar now sit in the middle of their buttons instead of slightly to the left.
- Updated components, among them the one for ZIP archives, with their latest fixes.

## 0.23.3

- The SVG viewer uses a newer drawing engine and still refuses specially crafted pictures that would keep it busy, including three new ways such a picture could slip past its limits.

## 0.23.2

- The built-in database engine is updated to fix a flaw a specially prepared database file could trigger when restoring a backup.
- Updated components for SSH connections, archives and the assistant connection, with their latest fixes.

## 0.23.1

- While a copy onto a phone runs, the panel showing the phone says so, Ctrl+R reports the device as busy, and copying the same file again says it is still being transferred.
- Assistants connected over MCP can no longer write into rCommander's program folder or move its files away, switch it to portable mode, or save a workspace that opens another computer's share.
- Text an assistant reads is now masked even when it begins with a web address, and an address with a password inside a text loses the password.
- Renaming to the same name in another upper or lower case no longer replaces a different file in a folder that tells case apart, such as a WSL folder.
- Overwriting on a server or a phone no longer loses the old file when the copy fails or is cancelled, and changing one file comment keeps the folder's other comments intact, on servers too.
- Quick View stays smooth on servers while an arrow key is held, and terminals pass the wheel and the right and middle button to programs such as tmux, htop and Midnight Commander.
- After a long context menu or drag during a copy the progress no longer stays stuck, and quitting with a hanging plugin closes after five seconds.
- Updates without a database change no longer copy the database first, thumbnails keep loading when a handler hangs, and the disk usage tool stops when its window closes.

## 0.22.0

- Right-click the button bar for its own menu: change or delete a button, edit the bar, pick the symbol size, switch to flat buttons or hide the bar.
- Button bar symbols now take any size from 16 to 48 pixels, with adjustable room around them and an optional flat look, for both bars.
- Copying onto a phone shows its real progress while the file goes over, and the copy dialog keeps the phone as the target instead of a folder on your disk.
- Long messages in the status lines are cut at their end and shown whole in a tooltip, instead of running under the parts beside them.

## 0.21.0

- Your own commands, a Start menu and button bars as in Total Commander: import .bar files, drop files on a button, run as administrator; bar buttons show icons with tooltips, and your own commands take a symbol of their own or one from a built-in collection.
- File lists gain a folder tree, thumbnails, git status, your own column sets and quick file filters, and they refresh by themselves when a folder changes; the path bar and cd understand folder variables such as %LOCALAPPDATA%, and old locked folders such as "Application Data" open the folder they point to.
- Internal associations open files by type with programs you choose (Alt+F3 uses the other viewer, Shift+F3 shows only the file under the cursor); find files searches inside archives and through Everything, and new tools find duplicate files and show what fills a disk.
- Files on SFTP and FTP servers open for editing through a local copy whose saves go back up; SSH connections can go through jump hosts, forward ports and log in with OpenSSH user certificates.
- Archives can be changed in place; copy and move take rename masks such as *.bak, multi-rename learned more of Total Commander's, and a portable mode keeps all data beside the program.
- New viewers show Office documents, the text of PDFs, the details of pictures, audio and video, and certificates and keys with their expiry, their chain and whether a key belongs to its certificate, without ever showing a private key; to-do lists (.todo) show in colour with their dates, and so do .env, .npmrc and other files holding credentials, without any plugin seeing them.
- In the viewer, Ctrl+A selects and Ctrl+C copies the whole text, not just the page you see; code in the Markdown preview shows in a monospaced font and, for common languages, in colour; the compare window can edit and hand off to another tool.
- The Themes settings show where each theme is used, and a right click on a theme uses it for the light or dark mode or a WSL distribution.

## 0.20.0

- Install and restart now downloads the update first when needed, so there is no separate Download step any more.
- Updates now install by themselves when you quit rCommander; switch it off under Settings > Updates. Quitting never waits for a download.
- Dialogs stay in front of the main window on Linux, and confirming a dialog or closing the Lister no longer sends rCommander behind other programs.
- SSH logins that ask for a one-time code: store the seed with the connection and rCommander answers with the current code; login scripts can send it too.
- Server inventories: an inventory plugin keeps a folder of connections in step with NetBox, Proxmox or another system.
- New viewers colour Terraform/HCL, Protocol Buffers, GraphQL, Ruby, Perl, Lua, VBScript, reStructuredText, LaTeX and BibTeX; Visual Studio solutions open in the config viewer with a tree.
- SVG files with huge arcs or deeply layered effects are refused as too complex at once instead of hanging the viewer.

## 0.19.0

- New viewers colour Dockerfiles, SQL, Makefiles, server configuration (nginx, Apache, SSH, crontab, hosts) and C, C++, C#, Java, Kotlin, Go and Rust in the Lister and Quick View.
- Viewers now recognise files by their whole name, such as Dockerfile or Makefile; JSONC, JSON5, JSON Lines and more config and shell files open coloured too.
- Bundled viewers come back after an old development install, and the plugin list names a package whose key is not trusted instead of calling it unsigned.
- Links to folders can be copied and moved; a setting chooses the folder's contents, the link itself or skipping it. A multi-rename that fails halfway undoes itself.
- Settings > MCP lists every call an agent made; an agent now asks before it reads a terminal's screen; new switches give a new token at every start and turn the log off.
- Terminal programs copy to the clipboard only from a terminal you see, with a switch for SSH; on Linux and macOS closing a terminal ends programs that ignore the hang-up.
- Revoked SSH host keys stop the connection, plain FTP asks before sending a password, SFTP upload rights are a setting, and a paused FTP copy no longer holds up others.
- Also fixed: export passwords need 8 characters, safer restores, private database files on Linux and macOS, % kept in Total Commander paths, no freeze from slow Explorer menu entries.

## 0.18.1

- Dragging files on Windows shows the drag picture and cursor from the start, and you can switch windows with Alt+Tab while dragging and drop there.
- After an update, What's new opens the changelog in your browser, and the notice closes with Close instead of Later.
- rCommander's winget package uses the current manifest format.

## 0.18.0

- Security update: a series of fixes from a code audit, for archives, the MCP server, the terminal, updates and file operations.
- A new MCP setting asks you before an agent reads or writes anything outside the folders the two panels show.
- Crafted tar and zip archives that unpack to far more than they hold are refused before anything is written.
- Moving files to another drive makes sure the copy is on disk before the original is deleted.
- Files downloaded from a server never become set-uid programs or writable by everyone; an agent cannot set such rights either.
- A program's output in the terminal can no longer make the panel change folder or type a command.
- A crash is now written to the error log, so it can be reported.

## 0.17.0

- Phones, tablets and cameras on USB appear in the drive bar on Windows and Linux: browse them, copy files both ways, make folders and delete. A setting turns this off.
- On an Android phone choose File transfer first; a locked phone shows a hint instead of an empty folder.
- Logging in over SSH no longer stalls when the SSH agent cannot sign with one key; the next key or method is tried.
- Damaged 7z archives are reported as an error instead of closing the program, and 7z archives you pack keep every name.
- The SVG viewer counts the work of every reused shape, embedded pictures included, so a crafted SVG can no longer slow it down.

## 0.16.1

- Security update of the zip library: a crafted zip archive could make the program quit instead of reporting an error.

## 0.16.0

- A Python viewer: .py, .pyw and .pyi files and Python scripts open coloured in the Lister and Quick View, f-strings and decorators included.
- On Windows a middle click or Shift+click on the taskbar button opens another rCommander window. A pin made earlier needs unpinning and pinning again once.
- Switching between workspaces no longer piles up tabs: by default a workspace shows only its own tabs, and a folder already open is never opened twice.
- The Plugins page sums up a plugin's calls and lists the latest ones behind a click; how many it lists is a setting, 0 hides the list.
- The drive setting in Settings > Folders now says what it means: any drive letter typed in the command line, d: was only the example.
- Plugins run on the newest Wasmtime with its security fixes; they are compiled once more at the first start.

## 0.15.0

- Eight more colour themes, each light and dark: Gruvbox, Dracula, Catppuccin, Tokyo Night, Everforest, Rosé Pine, Kanagawa and Ayu.
- Coming back from another program reads the local panels again, so a file you just saved appears; the cursor stays where it was.
- The addresses on the About page open in your browser; a button beside each copies it.
- On Linux the dialogs use the same font as the main window, and tiling window managers can float them by the window class rcommander-popup.
- On Windows the menu bar and its menus now take the theme's colours; the Windows menu is still a choice in Settings.
- The drive bar's menus open right under the button you click, » lists exactly the drives and servers that did not fit, and a folder's button lists only its servers.
- Workspaces: save what both panels show - tabs, folders, servers, terminals, the divider, even a theme - under a name and bring it back in one step with Ctrl+Shift+W, the command palette, the Workspaces menu or a key of its own; one can open at every start.
- The connection manager has a toolbar and a right-click menu to rename, move up and down, indent and outdent; entries keep the order you give them, dragging shows where they land, and any folder can get its own drive bar button.

## 0.14.0

- Give each WSL distribution its own light and dark theme: a panel on it, its tab and its terminal take those colours, so you see at a glance where you are.
- Switch the colour theme from the command palette (Ctrl+Shift+P): one entry per theme and mode, your own themes included.
- Put a theme on a key of its own in the keyboard settings; a key whose theme was deleted is marked and says so.
- On Linux under Wayland (for example GNOME or Hyprland), the copy, move and other file dialogs no longer leave an empty window behind.
- The update page now shows what a new version brings.

## 0.13.0

- Colour themes: choose a theme for light and one for dark mode, from Fluent, Classic, High contrast, Solarized, Nord or Mac, covering the whole window and the terminal.
- Make your own themes: duplicate one and edit every colour with a live preview of the window, a contrast warning, and export or import as a .rctheme file.
- A connection can carry its own theme: the panel and the SSH terminal of that server take its colours, so you see at a glance which server you are on.
- Your own colours from earlier versions become the theme Custom, and colours imported from Total Commander land there too.
- Install and update rCommander through Homebrew on macOS and Linux, Scoop and winget on Windows, and apt or dnf on Debian, Ubuntu and Fedora.
- An installation from a package manager is updated by it: the update page shows the command to run instead of installing by itself.

## 0.12.0

- rCommander looks like a Mac app on macOS: menus in the menu bar, Cmd works as Ctrl, macOS colours and fonts with your accent colour; the settings can switch the look and Cmd back.
- Plugins run on an updated WebAssembly engine that fixes three security flaws.
- Thanks to dogsventuring-sascha, who contributed the Mac look.

## 0.11.1

- SFTP servers on Windows or macOS that ignore upper and lower case are recognised: renaming a.txt to A.TXT works there, and copying a folder into itself under another case is refused.

## 0.11.0

- Select and copy in the Markdown preview: drag across paragraphs, lists, tables and code, double-click a word, Ctrl+A for all, Ctrl+C copies plain text.

## 0.10.0

- rCommander speaks German, French and Spanish beside English: choose the language in the settings, or leave it on Automatic to follow your system.
- The terminal keys stay on the same key on every keyboard: the key right of L (Ctrl+Ö, Ctrl+;) and the key left of 1 (Ctrl+^, Ctrl+`, Ctrl+²); menus show your layout's character.

## 0.9.1

- The first release you can download: 0.9.0 was announced but its packages never reached the download page. 0.9.1 brings everything 0.9.0 lists.

## 0.9.0

- rCommander is public: source, downloads and the handbook are on GitHub, and the website is rcommander.net.
- New packages for macOS on Apple Silicon and Intel, beside Windows and Linux.
- rCommander checks for updates, shows a notice when one is there, and installs a signed update on your word.
- Updates can also install by themselves when you quit or while rCommander is idle; a failed update is taken back.
- Closing rCommander now ends every terminal and its programs within about three seconds, so the program file can be replaced.
- Help > About links the source, the handbook and the changelog.

## 0.8.7

- Searching backwards in the viewer (F3) on a large file on an FTP server is much faster: a match near the start of a 256 MiB file is found in seconds instead of about two minutes.

## 0.8.6

- An assistant's call confirmed with a code, or allowed for the session, runs on exactly the files that were shown; if a panel has moved to another folder by then, nothing happens.
- Moving a file on the same drive never replaces a file that appeared under the target name in the meantime; you are asked instead.
- Pasting text with a control character such as Ctrl+C into a terminal asks first, as pasting several lines does.
- A file opened from an archive is unpacked into a folder only you can read.
- A plugin is installed only from the exact file its preview showed.
- The colour picker stays in front of rCommander's window, and Quick Connect refuses port 0.
- Many small speed-ups: selecting in large folders, file search page by page, the connection tree, the Lister and the settings dialog.

## 0.8.5

- FTP folders show their links at once; a link is looked up when you open, enter or copy it, and a link to a folder then shows as a folder.
- A new setting, Look up FTP links when listing (Transfers), looks up every link of a listing as before.

## 0.8.4

- Unpacking many files from a solid 7z or a compressed tar archive is much faster, and cancelling stops at once.
- Viewing a large file on an FTP server reads from where you jump to instead of from the start, also when searching backwards.
- Chinese, Japanese, emoji and accented characters are drawn correctly in the terminal, which also keeps up better with fast output.
- Large FTP folders fill in while they arrive instead of after a long wait.
- Masks separate by spaces as well as semicolons and keep quoted masks together, in selecting, searching, unpacking and synchronizing, as in Total Commander.
- The synchronize list keeps its rows filled when the window is resized, like the other lists.

## 0.8.3

- Copy, move and delete work on exactly what their dialog showed, even if the selection changes before you press OK.
- A second archive password question waits until the first is answered instead of pushing it away; none is lost or asked twice.
- Touchpads scroll smoothly in the panels, search results, compare, sync and multi-rename lists.
- A plugin update signed by another key than the installed plugin is refused until you remove the old one.
- cmd and Windows PowerShell always start from Windows itself, never a program of the same name in PATH.
- At most 5 agent keys are offered per SSH login, the connection's own key first (Settings, Terminal).
- Older automatic database backups are removed, the newest 10 are kept (Settings, Exchange).
- An AI assistant can no longer write Git hooks or VS Code tasks, and files it copies are checked again just before they are read.

## 0.8.2

- An AI assistant's question now runs exactly what it shows: changing the selection or folder while you read no longer changes what is deleted, copied or opened.
- An assistant's command that carries a password or token is refused instead of being shown to you masked.
- Unpacking or copying out of an archive over an existing file no longer loses that file when the entry is damaged or you cancel.
- On the .. line without a selection, pack, unpack, checksum and multi-rename do nothing instead of taking the first file.
- A file dropped from Explorer lands in the panel under the pointer, also with the divider moved or a panel maximized.
- The import pages read only the file you previewed, and Quick Connect asks twice for a new master password.
- xz and 7z archives that need too much memory to unpack are refused (Settings, Folders, Archive decoder memory).
- Cancelling on an FTP server no longer makes the next command read the wrong answer; security updates of libraries.

## 0.8.1

- In the connection manager, Shift+Enter opens a terminal on the selected SSH server and Ctrl+Enter connects to it, straight from the list or the filter.
- Fixed a one-pixel see-through line between the dark menu bar and the panels on Windows 11.

## 0.8.0

- The connection manager (Ctrl+F) opens with the cursor in its list, on the connection you used last; typing a letter there filters (Settings, Keyboard).
- Duplicate a connection with Shift+F5 or the Duplicate button: the copy keeps its password and key, and its name is ready to change.
- d: in the command line opens the other panel's folder even when this panel is already on that drive, as in Total Commander (Settings, Folders).

## 0.7.0

- Packing, unpacking, checksums, synchronizing and multi-rename start at once instead of waiting behind a running copy (Settings, Transfers).
- The Total Commander import also brings its colours, its colours by file type and the file lists' font.
- A package for Linux on 64-bit ARM.

## 0.6.1

- Ctrl+Alt+V pastes a screenshot into a terminal as the path of an image file, so Claude Code and similar programs can read it, also on an SSH server (Windows; Settings, Terminal).

## 0.6.0

- Copy and paste in a terminal as in Windows Terminal: Ctrl+C or a right click copies selected text, Ctrl+V pastes, and copying on select can be switched on (Settings, Terminal).
- Copying inside programs that take the mouse, such as Claude Code, now reaches the clipboard, also over SSH; hold Shift to select in the terminal itself.
- Alt with a letter in a terminal goes to the program instead of opening a menu.
- A new folder (F7) is made at once, even while a large copy or move runs in the background.
- The active panel's blue border now runs all round, also along the top.
- An AI assistant's connection to rCommander closes when rCommander does, so an update can replace the files.

## 0.5.2

- When an AI assistant runs commands in a terminal or on a server, you can allow it there for 30 minutes instead of confirming every single command.
- The status bar shows what an AI assistant may do without asking; a click takes it all back. The time can be changed or the offer switched off (Settings, MCP server).

## 0.5.1

- Shells and the programs they started now close together with rCommander on Windows, also after a crash; a new setting keeps started programs running (Settings, Terminal).
- The login-script editor is clearer: numbered steps joined by a line, the secret chosen from a list, arrow buttons to reorder, Save and Delete at the bottom.
- A warning marks a Send secret step that does not follow a wait for a password prompt; it can be switched off (Settings, Terminal).

## 0.5.0

- Linux now has the menu bar too: File, Mark, Commands, Net, View, Configuration and Help at the top, by mouse or Alt with the underlined letter.

## 0.4.7

- A new setting lets Space select an entry and keep the cursor on it instead of moving to the next line (Settings, Folders).

## 0.4.6

- Shared credentials: keep a user, password and key once in the connection manager and let many connections use them; change the password once for all.
- An AI assistant can list and organise shared credentials, but never sees their secrets or points a connection at one.

## 0.4.5

- A connection's password can come from the Windows Credential Manager, without a plugin: choose it under the connection, search, pick the entry.
- When the password manager no longer has the chosen entry, connecting says so and asks you to pick it again.

## 0.4.4

- A plugin's secret setting, such as an access token, is typed hidden on the Plugins page and never shown to an AI assistant.
- The Plugins list shows when a password manager plugin is locked, not answering or has no licence.

## 0.4.3

- A connection's password, private key or passphrase can come from a password manager plugin instead of rCommander's vault: choose the source under the connection, search, pick the entry.
- The secret is fetched from the password manager at every connect and never stored; a locked or unreachable password manager is named when you connect.

## 0.4.2

- Colours by file type now colour the extension column of the full view too, not only the name.
- The scroll bar of the settings pages stands at the window's right edge, as on the other pages.

## 0.4.1

- Pick colours in Windows' colour dialog: Choose... beside every colour of the Colours tab, and ... at each rule's colours.

## 0.4.0

- Choose your own colours for the file lists, as in Total Commander: text, background, cursor, marked names and the accent, for the light and the dark look.
- Colour file names by type: rules such as *.exe in red, with a preview and a warning when text gets hard to read.

## 0.3.1

- A graphics driver reset no longer fills the database with gigabytes of errors that slowed rCommander down; a database bloated that way shrinks back by itself.
- When the graphics card loses its device, rCommander asks whether to restart instead of freezing; switch it off under Settings -> Appearance.
- The queue window marks running jobs, lines up each file under its path and shows the speed of all running jobs together.
- F2 in a copy's progress window sends it to the background, as F2 in the copy dialog puts it into the queue.

## 0.3.0

- Alt with the underlined letter works in every dialog - properties, pack, checksums, find files, compare, connections, queue, settings - and ticks checkboxes or jumps to a field too.
- Recording a new key in Settings -> Keyboard -> Shortcuts no longer presses a button when you type its letter.

## 0.2.0

- Folder tabs as in Total Commander - Ctrl+T, Ctrl+W, Ctrl+Tab, locked tabs, drag to reorder - with a history per tab and a hotlist on Ctrl+D; » and Ctrl+Shift+A list them all; tabs survive a restart.
- F5 to F8 as in Total Commander: OK runs at once, F2 queues; the queue shows every job, the bar its first five; F7 offers the name under the cursor; cut copies resume; F8 deletes for good.
- Drag files between panels, in from or out to the Explorer, a mail or a browser; Ctrl+C/X/V exchange files with the Explorer; change any key in Settings -> Keyboard -> Shortcuts.
- Multi-rename on Ctrl+M with masks, preview, presets and undo; compare files and folders, synchronize them; checksum files made and verified, .sfv with Enter; split, combine; find on Alt+F7.
- F3 or Ctrl+Q show text, hex, pictures, SVG, Markdown, .nfo art; Ctrl+wheel sizes text; plugins colour JSON, XML, YAML, CSV, configs, scripts, diffs, logs, web code (7: tree, source); properties.
- Zip, 7z and tar archives open like folders: test, unpack, pack, F3 and F4 on a file, F5 copies folders out, Skip all; tabs inside them survive a restart; safe from archive bombs.
- A connection manager on Ctrl+F - type to filter - with secrets in a vault that locks on Win+L, sleep and after 8 hours, then carries on once unlocked; imports from ssh config, TC and RDM.
- SSH, FTP and FTPS servers in a panel, first files at once, plain FTP flagged, the terminal there is the server's shell; F5/F6 copy to drives and between servers, resume; Ctrl+Shift+F disconnects.

## 0.1.0

- Two file panels with Total Commander's keys: full and brief views, sort by column, Owner column; drag widths, divider, scroll bar; long names end in …, whole on hover; Explorer's icons and menu.
- Select as in Total Commander or with Ctrl/Shift+click as in the Explorer: Insert, Space, Shift with the arrows, Num+ and Num- by a mask, Num* inverts; marked rows keep their font.
- A Windows menu bar, dark in dark mode; Enter opens or starts a file; a command line, quick search and a filter; Copy name and full path; the path above a panel is clickable.
- A drive bar with drives, free space and WSL; a drive the other panel shows opens at its folder; Alt+F1/F2 map and disconnect network drives, which reconnect when opened; slow shares never freeze.
- Ctrl+Ö turns a panel into a terminal in its folder and back, Ctrl+Ä spreads it over the window; Ctrl+Shift+Ö picks the shell, Ctrl+Shift+A lists the sessions; it never moves a panel to a share.
- Every dialog and question in a movable window of its own, as in Total Commander; Browse... beside paths; in every dialog Tab, Alt+letter, Escape, F10 or X cancel.
- Back up rCommander's data from the menu bar or with "rcommander backup"; export settings, connections, host keys and hotlist, encrypted if you like, and import them on another PC.
- AI assistants drive rCommander over MCP, asking you first (Deny preselected) before anything risky; they never see secrets, write into rCommander's, SSH or autostart folders, or keep the vault open.
