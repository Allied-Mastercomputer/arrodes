# Changelog

What each version changed for the person who uses it. The newest stands first. What is still wrong is one list in
[issue 9](https://github.com/Allied-Mastercomputer/arrodes/issues/9).

A change is written here in the commit that makes it, under "Unreleased". When the version is raised, that
part gets its number and its date.

## [Unreleased]

## [0.4.2] - 2027-01-02

### Changed
- Before an export the size of the video is learned by writing pieces of it, and no longer only reckoned: what was told as 10.2 MB had been 13.9 MB
- Recording and exporting without the encoder of the graphics card take about 400 MB less memory on a processor with many cores
- While the size of a video is still worked out the window says so, and shows it in whole megabytes until it is known
- A finished video is closed without a question when only its size, rate or kind was chosen. What was cut is still asked about
- The encoder of the graphics card is tried again a month after it was given up
- The frame around a recording is drawn again only when it changes, and no longer over the whole monitor with every second of the clock
- A tab of a picture that is not seen keeps its picture once, and no longer up to four times

### Fixed
- At 60 pictures a second about one picture in fifty was lost and the one before it shown twice, where the screen moves without a rest
- With several videos in tabs the one that is seen has its picture at once. They had waited for each other
- A recording ends with the picture that was seen when it was stopped. The last one had stood still for up to a sixth of a second
- Several files that are opened together each have a tab, in their order. Before, only one of several videos was seen

## [0.4.1] - 2027-01-01

### Added
- The right button on a mark opens a menu: copy it, double it, bring it to the front or the back, hold it fast, remove it ([da81b99](https://github.com/Allied-Mastercomputer/arrodes/commit/da81b99))
- [ and ] make a line thinner and thicker, and words smaller and larger ([da81b99](https://github.com/Allied-Mastercomputer/arrodes/commit/da81b99))
- The sound of the machine is switched in the bar while it records ([da81b99](https://github.com/Allied-Mastercomputer/arrodes/commit/da81b99))
- The folders of videos and pictures are opened from the settings ([da81b99](https://github.com/Allied-Mastercomputer/arrodes/commit/da81b99))
- While a region is drawn, Shift holds a square and Space moves it ([da81b99](https://github.com/Allied-Mastercomputer/arrodes/commit/da81b99))
- In a finished video K plays and stops, and a press on its pictures goes to that moment ([da81b99](https://github.com/Allied-Mastercomputer/arrodes/commit/da81b99))
- The parts of a video change places: drag one over the others, or move it with Alt and an arrow key. Texts, zooms and what is hidden go along ([0dc7e67](https://github.com/Allied-Mastercomputer/arrodes/commit/0dc7e67))
- Several marks are turned and resized together by the frame around them ([8b30df6](https://github.com/Allied-Mastercomputer/arrodes/commit/8b30df6))
- "Save as" offers PNG and JPEG ([2ab0412](https://github.com/Allied-Mastercomputer/arrodes/commit/2ab0412))
- A ring of actions around the pointer, called from every program with Alt and the key below Escape: flick towards one and let go, or press its number. While something is recorded it steers the recording ([47f18b0](https://github.com/Allied-Mastercomputer/arrodes/commit/47f18b0))
- Settings have a page for the ring: what is in it, in which order, and how it is called. The side button of the mouse can call it too ([5cf2600](https://github.com/Allied-Mastercomputer/arrodes/commit/5cf2600))
- A thin line on an edge of the screen opens half of the ring. It can be dragged along the edges, sent away for an hour, or turned off ([5cf2600](https://github.com/Allied-Mastercomputer/arrodes/commit/5cf2600))
- The first time the main window is closed, three steps show how the ring is used ([5cf2600](https://github.com/Allied-Mastercomputer/arrodes/commit/5cf2600))
- Tabs are dragged to another place or moved with Alt and an arrow key, and Ctrl+Shift+T opens the one that was closed last ([5cf2600](https://github.com/Allied-Mastercomputer/arrodes/commit/5cf2600))
- In the video editor the wheel with Ctrl comes closer on the timeline, and a press on the picture plays and stops ([811a2ab](https://github.com/Allied-Mastercomputer/arrodes/commit/811a2ab))
- The bar of a recording can stand upright and be made small, and is the next time as it was left. The ring shows in its middle what is about to be taken ([ae44c83](https://github.com/Allied-Mastercomputer/arrodes/commit/ae44c83))
- Ctrl+Z in the library brings back what went to the bin ([dab7bba](https://github.com/Allied-Mastercomputer/arrodes/commit/dab7bba))
- With GIF as the usual kind of video, a quick recording becomes a GIF by itself; the video is kept as well ([dab7bba](https://github.com/Allied-Mastercomputer/arrodes/commit/dab7bba))
- A drawing that was saved to be edited later opens in Arrodes with a double click in its folder ([c4247b0](https://github.com/Allied-Mastercomputer/arrodes/commit/c4247b0))
- Ctrl+Shift+6 opens the main window from everywhere, also when it was closed. It can be changed in the settings ([a3fd5b9](https://github.com/Allied-Mastercomputer/arrodes/commit/a3fd5b9))
- The page on which a tab is chosen speaks Vietnamese when Arrodes does ([a3fd5b9](https://github.com/Allied-Mastercomputer/arrodes/commit/a3fd5b9))
- A finished video is played with Space, stepped through with the arrows and copied with Ctrl+C ([e9b64b6](https://github.com/Allied-Mastercomputer/arrodes/commit/e9b64b6))
- The part of a picture can be put right: drag beside it for another one, move it with the arrows, resize it with Shift and the arrows ([e9b64b6](https://github.com/Allied-Mastercomputer/arrodes/commit/e9b64b6))
- The wheel makes a line thicker or thinner while drawing over the screen, and Ctrl+X cuts a mark ([e9b64b6](https://github.com/Allied-Mastercomputer/arrodes/commit/e9b64b6))
- "Shortcuts" in the main window and in the tray opens the sheet with all keys, as F1 does ([e9b64b6](https://github.com/Allied-Mastercomputer/arrodes/commit/e9b64b6))

### Changed
- The arrow of the File button stands behind its name, and a narrow part on the timeline keeps its name readable ([2bccf0b](https://github.com/Allied-Mastercomputer/arrodes/commit/2bccf0b))
- Pictures are taken without the pointer. It has a switch of its own there, apart from that of videos ([da81b99](https://github.com/Allied-Mastercomputer/arrodes/commit/da81b99))
- The panel of the video editor has the whole height of the window, and the rows of the timeline always take the same room ([da81b99](https://github.com/Allied-Mastercomputer/arrodes/commit/da81b99))
- The main window comes back where it was left ([da81b99](https://github.com/Allied-Mastercomputer/arrodes/commit/da81b99))
- The picture in the tray is red while something is recorded ([da81b99](https://github.com/Allied-Mastercomputer/arrodes/commit/da81b99))
- The settings tell the whole path of a folder, and not its last two names ([9ebabf7](https://github.com/Allied-Mastercomputer/arrodes/commit/9ebabf7))
- The buttons of a recording bar tell their names beside the bar, and no longer over its other buttons ([9ebabf7](https://github.com/Allied-Mastercomputer/arrodes/commit/9ebabf7))
- The video editor finds a picture of the video faster ([9ebabf7](https://github.com/Allied-Mastercomputer/arrodes/commit/9ebabf7))
- The video editor shows its strip of pictures little by little, and no longer only once all of them and the sound are read ([0dc7e67](https://github.com/Allied-Mastercomputer/arrodes/commit/0dc7e67))
- An empty library says what is missing, and leads to the place where it is made ([8b30df6](https://github.com/Allied-Mastercomputer/arrodes/commit/8b30df6))
- The card of a finished video goes by itself after the time that is set for cards, as that of a picture does ([8b30df6](https://github.com/Allied-Mastercomputer/arrodes/commit/8b30df6))
- A new logo, drawn for every size from 16 to 256 pixels ([811a2ab](https://github.com/Allied-Mastercomputer/arrodes/commit/811a2ab))
- The frames a second are chosen in the main window and no longer in the bar before a recording ([ae44c83](https://github.com/Allied-Mastercomputer/arrodes/commit/ae44c83))
- The cards in the corners of the screen no longer lie over the taskbar ([ae44c83](https://github.com/Allied-Mastercomputer/arrodes/commit/ae44c83))
- Escape no longer closes the tab of a picture; Ctrl+W and its cross do ([dab7bba](https://github.com/Allied-Mastercomputer/arrodes/commit/dab7bba))
- A GIF opens in the program Windows has for it ([dab7bba](https://github.com/Allied-Mastercomputer/arrodes/commit/dab7bba))
- A file that is made of a video is called like that video ([dab7bba](https://github.com/Allied-Mastercomputer/arrodes/commit/dab7bba))
- "Take another" is now "Take again": the wrong picture is given up and not kept, and the choice is there again ([e9b64b6](https://github.com/Allied-Mastercomputer/arrodes/commit/e9b64b6))
- Library: a press takes one file, Ctrl adds one, Shift takes a row, the arrows go on, and Ctrl+F searches. Before, every press added one more ([7d8c1b1](https://github.com/Allied-Mastercomputer/arrodes/commit/7d8c1b1))
- Pictures and videos remember apart what is captured. A picture begins with dragging a part ([e9b64b6](https://github.com/Allied-Mastercomputer/arrodes/commit/e9b64b6))

### Fixed
- What is drawn and not saved is still there after a crash or a power cut: it waits in the library ([da81b99](https://github.com/Allied-Mastercomputer/arrodes/commit/da81b99))
- A recording of the screen leaves the pointer out when that is wanted ([da81b99](https://github.com/Allied-Mastercomputer/arrodes/commit/da81b99))
- "Edit first" begins with the clicks, the ring around the pointer and the keys as they were set ([da81b99](https://github.com/Allied-Mastercomputer/arrodes/commit/da81b99))
- The right button that leaves the choosing of a region no longer opens a menu of what lies below ([da81b99](https://github.com/Allied-Mastercomputer/arrodes/commit/da81b99))
- The small card of a recorded tab shows that tab, also when another one is in front, and its video is named after it ([da81b99](https://github.com/Allied-Mastercomputer/arrodes/commit/da81b99))
- "Zoom at every click" takes no zoom away where nobody clicked ([da81b99](https://github.com/Allied-Mastercomputer/arrodes/commit/da81b99))
- "Good" and "Smaller file" make the file about as large as it was told: what was told as 4.5 MB had been 10.2 MB ([8b30df6](https://github.com/Allied-Mastercomputer/arrodes/commit/8b30df6))
- While an app is recorded, the pointer over another window is no longer drawn into the video of the app ([8b30df6](https://github.com/Allied-Mastercomputer/arrodes/commit/8b30df6))
- Arrodes could end by itself a few seconds after its start, while it read the pictures of videos ([ae44c83](https://github.com/Allied-Mastercomputer/arrodes/commit/ae44c83))
- A picture that was copied in another program is pasted before a mark that was copied earlier ([9f93cfe](https://github.com/Allied-Mastercomputer/arrodes/commit/9f93cfe))
- Ctrl+S saves while a text is being typed ([9f93cfe](https://github.com/Allied-Mastercomputer/arrodes/commit/9f93cfe))
- A video is named after the window that was clicked, and not after the one that was in front before ([5cf2600](https://github.com/Allied-Mastercomputer/arrodes/commit/5cf2600))
- In the narrowest window the panel of the picture editor lies over the picture and takes no room from the bar ([5cf2600](https://github.com/Allied-Mastercomputer/arrodes/commit/5cf2600))
- The size told before the export of a video follows the part that is kept ([811a2ab](https://github.com/Allied-Mastercomputer/arrodes/commit/811a2ab))
- Menus and key hints of other programs are no longer counted as apps to record ([ae44c83](https://github.com/Allied-Mastercomputer/arrodes/commit/ae44c83))
- What is hidden can no longer be read: blocks and blur grow with the size of the writing, in pictures and in videos ([dab7bba](https://github.com/Allied-Mastercomputer/arrodes/commit/dab7bba))
- A changed picture that was only copied is not lost: closing it asks first ([dab7bba](https://github.com/Allied-Mastercomputer/arrodes/commit/dab7bba))
- Looking around in a picture no longer marks it as changed ([dab7bba](https://github.com/Allied-Mastercomputer/arrodes/commit/dab7bba))
- The keys that steer Arrodes are not in the videos it makes ([dab7bba](https://github.com/Allied-Mastercomputer/arrodes/commit/dab7bba))
- "Record another" and then Escape brings the finished video back, with its trimming ([dab7bba](https://github.com/Allied-Mastercomputer/arrodes/commit/dab7bba))
- The space bar plays a finished video also after something else was pressed ([dab7bba](https://github.com/Allied-Mastercomputer/arrodes/commit/dab7bba))
- "Folder" of a finished video opens with the file chosen ([dab7bba](https://github.com/Allied-Mastercomputer/arrodes/commit/dab7bba))
- The highlighter begins in yellow and keeps its own colour ([dab7bba](https://github.com/Allied-Mastercomputer/arrodes/commit/dab7bba))
- Two pictures that changed places go back in one step, with their numbers ([dab7bba](https://github.com/Allied-Mastercomputer/arrodes/commit/dab7bba))
- Library: Enter answers the question about several files, Escape gives the search up, and a file that got another name stays chosen ([dab7bba](https://github.com/Allied-Mastercomputer/arrodes/commit/dab7bba))
- Library: long names are cut in the middle, so that the time is seen; the whole name shows when the pointer rests on it ([dab7bba](https://github.com/Allied-Mastercomputer/arrodes/commit/dab7bba))
- Library: the answer after deleting covers neither the filter nor the search ([dab7bba](https://github.com/Allied-Mastercomputer/arrodes/commit/dab7bba))
- The panel of a sheet stays in its place when a picture is chosen ([dab7bba](https://github.com/Allied-Mastercomputer/arrodes/commit/dab7bba))
- Print Screen opens Arrodes as soon as it is chosen. Before, Windows could go on opening its own snipping tool ([c4247b0](https://github.com/Allied-Mastercomputer/arrodes/commit/c4247b0))
- "Quick" and "Edit first" can be chosen by pressing anywhere on their line ([c4247b0](https://github.com/Allied-Mastercomputer/arrodes/commit/c4247b0))
- A picture whose rest is dimmed has no light line at its edge in the editor. The saved file never had one ([c4247b0](https://github.com/Allied-Mastercomputer/arrodes/commit/c4247b0))
- A browser tab on which nothing moves is recorded with its picture. Before, the video had only sound ([a3fd5b9](https://github.com/Allied-Mastercomputer/arrodes/commit/a3fd5b9))
- A video with few pictures is completed. Before, "Saving the video" could stand there for ever ([a3fd5b9](https://github.com/Allied-Mastercomputer/arrodes/commit/a3fd5b9))
- After a tab was recorded the keys go to the window with the video, and no longer to the browser ([a3fd5b9](https://github.com/Allied-Mastercomputer/arrodes/commit/a3fd5b9))
- A picture that is begun in the menu of the tray does not show that menu ([a3fd5b9](https://github.com/Allied-Mastercomputer/arrodes/commit/a3fd5b9))
- Steps: F5 and the other keys of its kind are named, and the keys of Arrodes itself are left out ([a3fd5b9](https://github.com/Allied-Mastercomputer/arrodes/commit/a3fd5b9))
- The samples of the themes in the settings are seen whole ([a3fd5b9](https://github.com/Allied-Mastercomputer/arrodes/commit/a3fd5b9))
- Record steps with its key or from the tray opens the window with the steps. Before, they were recorded and nothing showed it ([7bb25f6](https://github.com/Allied-Mastercomputer/arrodes/commit/7bb25f6))
- The card of the last moments tells how long the video really is ([7bb25f6](https://github.com/Allied-Mastercomputer/arrodes/commit/7bb25f6))
- Library: the old name is marked when a file is renamed, so the first letter takes its place ([7d8c1b1](https://github.com/Allied-Mastercomputer/arrodes/commit/7d8c1b1))
- A text that was just typed can be moved and resized at once ([e9b64b6](https://github.com/Allied-Mastercomputer/arrodes/commit/e9b64b6))
- The whole picture is copied, also right after a mark was drawn on it ([e9b64b6](https://github.com/Allied-Mastercomputer/arrodes/commit/e9b64b6))
- Ctrl+V puts in the picture that was copied last, and not an older mark ([e9b64b6](https://github.com/Allied-Mastercomputer/arrodes/commit/e9b64b6))
- Steps: the buttons stay in their places after copying ([e9b64b6](https://github.com/Allied-Mastercomputer/arrodes/commit/e9b64b6))
- Video editor: the end that is pulled follows the pointer. Before, pulling the start moved the end of the video ([d3de8fa](https://github.com/Allied-Mastercomputer/arrodes/commit/d3de8fa))
- Video editor: a press on the video goes to that moment, and the tools no longer move away when a zoom, a hidden place or a text is added ([d3de8fa](https://github.com/Allied-Mastercomputer/arrodes/commit/d3de8fa))
- Video editor: moments that were marked in a quick video are on the timeline, also after the app was closed ([d3de8fa](https://github.com/Allied-Mastercomputer/arrodes/commit/d3de8fa))
- The bars that trim a video stand beside the part that is kept, and cover neither it nor a mark ([d3de8fa](https://github.com/Allied-Mastercomputer/arrodes/commit/d3de8fa))
- Crop: the part to keep is drawn right on the picture, in the video editor and in the picture editor ([d3de8fa](https://github.com/Allied-Mastercomputer/arrodes/commit/d3de8fa))
- Text in the picture editor begins larger ([d3de8fa](https://github.com/Allied-Mastercomputer/arrodes/commit/d3de8fa))
- A region that reaches over to the next monitor ends where the button is let go there ([2df1ebc](https://github.com/Allied-Mastercomputer/arrodes/commit/2df1ebc))
- The main window is never higher than the screen has room for, so the button to start is always seen ([2df1ebc](https://github.com/Allied-Mastercomputer/arrodes/commit/2df1ebc))
- A screen of 4K is recorded with nearly 30 new pictures a second, where a laptop had 20 to 24 before ([12bc4e1](https://github.com/Allied-Mastercomputer/arrodes/commit/12bc4e1))
- A video does not end in black when the recorded screen is unplugged ([12bc4e1](https://github.com/Allied-Mastercomputer/arrodes/commit/12bc4e1))
- Windows open on the monitor that is worked on ([2df1ebc](https://github.com/Allied-Mastercomputer/arrodes/commit/2df1ebc))
- The pressed keys follow the region when its edge is pulled ([2df1ebc](https://github.com/Allied-Mastercomputer/arrodes/commit/2df1ebc))
- Home, the arrows, Delete and Pause have their own names in a video when another program sends them ([1195f32](https://github.com/Allied-Mastercomputer/arrodes/commit/1195f32))

## [0.4.0] - 2026-12-31

The first version given out since 0.2.3. This is what is new since then; the versions below have every change.

### Added
- One main window for recording, pictures, editing, the library and the settings
- Recording an app, a browser tab, or a region that reaches over several screens, at 24, 30 or 60 pictures a second
- An editor for videos: cut, zoom, hide, write, set a ground, and change the sound, also in a video from elsewhere
- An editor for pictures: several files in tabs, marks that can be moved, resized and turned, and drawings that keep their layers
- "New picture", "New video" and "Take another": the next one is one press away
- Pressed keys can be moved, made larger and given another look, also while recording
- Print Screen can be the shortcut. The app takes it from Windows when asked, and gives it back
- Linux (Wayland), with a package for Debian and Ubuntu
- A log a fault can be found with: "Open the log folder" in the menu of the tray

### Changed
- Camera, sound, keys and the rate can be changed while recording
- Save in the picture editor makes a PNG or JPEG that anybody can open, and Save as asks the system for a name and a folder
- The main window stays open until the person closes it

### Fixed
- The screen does not zoom in and back for a moment when a region is asked for
- Recordings of an app, and those with the camera on, keep their full rate
- A recording goes on when Windows ends the capture or the sound device changes, and the machine stays awake
- The chosen tab stays in sight when the window is made narrower ([d39ac1c](https://github.com/Allied-Mastercomputer/arrodes/commit/d39ac1c))

### Before you start it
- Quit an older version from its tray menu first: versions up to 0.3.9 do not make room for a newer one
- Two screens with different scales have not been tried yet. What is known to be wrong is in [issue 2](https://github.com/Allied-Mastercomputer/arrodes/issues/2)

## [0.3.12] - 2026-12-31

### Fixed
- Everything about a mark stands beside the picture again and covers none of it, and the size of the line stays in the bar ([46c7ac7](https://github.com/Allied-Mastercomputer/arrodes/commit/46c7ac7))
- All nine colours to fill a shape with are seen ([46c7ac7](https://github.com/Allied-Mastercomputer/arrodes/commit/46c7ac7))
- The question about pictures that are not saved keeps its answers in sight, however many pictures there are ([46c7ac7](https://github.com/Allied-Mastercomputer/arrodes/commit/46c7ac7))

## [0.3.11] - 2026-12-31

### Added
- Several pictures and videos are open in one window at the same time, each in a tab of its own ([9d3753b](https://github.com/Allied-Mastercomputer/arrodes/commit/9d3753b))
- "New picture" and "New video" in that window begin at once (Ctrl N), and the result comes as one more tab. The arrow beside
  them has the other ways: a region, an app, the screen, an empty sheet, what was copied, or a file ([9d3753b](https://github.com/Allied-Mastercomputer/arrodes/commit/9d3753b))
- "Take another" after a picture was taken, and the hotkey does the same. The last picture waits in the Library with its marks ([b2dc21d](https://github.com/Allied-Mastercomputer/arrodes/commit/b2dc21d))
- "Save to edit later" in the picture editor keeps every mark movable, in a file of this app ([b2dc21d](https://github.com/Allied-Mastercomputer/arrodes/commit/b2dc21d))

### Fixed
- Save in the picture editor makes a picture of everything on the sheet that anybody can open, and no longer a file of this app ([b2dc21d](https://github.com/Allied-Mastercomputer/arrodes/commit/b2dc21d))
- Save as asks the system for the name and the folder ([b2dc21d](https://github.com/Allied-Mastercomputer/arrodes/commit/b2dc21d))
- A drawing with layers that is copied or dragged out of the Library goes out as a PNG ([b2dc21d](https://github.com/Allied-Mastercomputer/arrodes/commit/b2dc21d))
- The picture no longer jumps when a mark is chosen in a narrow window. The bar above has one row at any width, and what finds no
  room there is in a list, in a card or under "More tools" ([d46dbc4](https://github.com/Allied-Mastercomputer/arrodes/commit/d46dbc4))
- A picture that was just taken and opened in the editor is not lost without a word when it is closed ([cffc9a4](https://github.com/Allied-Mastercomputer/arrodes/commit/cffc9a4))

### Changed
- The main window stays open while a picture is taken, and comes back after a recording. Only the person closes it ([5d05aa9](https://github.com/Allied-Mastercomputer/arrodes/commit/5d05aa9))
- The main window is still at the place that was chosen in it, and no longer goes back to "Record video" ([5d05aa9](https://github.com/Allied-Mastercomputer/arrodes/commit/5d05aa9))

## [0.3.10] - 2026-12-30

### Fixed
- The bar says so when the program in front runs as administrator: Windows keeps its keys and clicks from the video
- Pressed keys, clicks and the camera's frame are as large in an edited video as they were while it was recorded
- A version that is started takes the place of another one that runs, which asks first when a recording would be lost.
  Versions up to 0.3.9 do not know this yet and have to be quit once
- The preview of a recorded tab no longer claims that the tab is behind others

## [0.3.9] - 2026-12-30

### Fixed
- The screen does not zoom in and back for a moment when a region is asked for, and all monitors turn dark together ([301a8c4](https://github.com/Allied-Mastercomputer/arrodes/commit/301a8c4))
- Cards, the bar and the other small windows are seen only once they stand in their place, and do not flash up in a corner first ([301a8c4](https://github.com/Allied-Mastercomputer/arrodes/commit/301a8c4))
- The frame of a region that reaches over two monitors is shown on both ([301a8c4](https://github.com/Allied-Mastercomputer/arrodes/commit/301a8c4))

### Added
- A log a fault can be found with: a file for each day, kept for two weeks, with the time, the place in the code and the
  size of every window. "Open the log folder" in the menu of the tray leads there; `README.md` says how to read it ([301a8c4](https://github.com/Allied-Mastercomputer/arrodes/commit/301a8c4))

## [0.3.8] - 2026-12-30

### Fixed
- A setting that this version cannot read costs only itself. Before, one bad line put every setting back ([75d22dc](https://github.com/Allied-Mastercomputer/arrodes/commit/75d22dc))
- "Start with Windows" opens the version that was used last, also when it lies in another folder ([75d22dc](https://github.com/Allied-Mastercomputer/arrodes/commit/75d22dc))

## [0.3.7] - 2026-12-30

### Fixed
- Recording a browser tab: everything after the first moment was garbage ([93017fa](https://github.com/Allied-Mastercomputer/arrodes/commit/93017fa))
- Recording an app: 7 to 20 pictures a second instead of 30 ([e42944d](https://github.com/Allied-Mastercomputer/arrodes/commit/e42944d))
- Recording with the camera on: 7 to 16 pictures of the screen a second instead of 30 ([73ce2cf](https://github.com/Allied-Mastercomputer/arrodes/commit/73ce2cf))
- Recording a whole screen: the bar and the pressed keys lay over each other, and neither could be reached ([a842273](https://github.com/Allied-Mastercomputer/arrodes/commit/a842273))
- The window that opens after a recording is seen in front of the program that is used ([73ce2cf](https://github.com/Allied-Mastercomputer/arrodes/commit/73ce2cf))
- The window of the steps is not in the pictures of the steps ([7e7d1af](https://github.com/Allied-Mastercomputer/arrodes/commit/7e7d1af))
- A recording to edit begins with the first picture of the camera, and not with black ([7e7d1af](https://github.com/Allied-Mastercomputer/arrodes/commit/7e7d1af))
- A video that came to its end can be played again ([7e7d1af](https://github.com/Allied-Mastercomputer/arrodes/commit/7e7d1af))

## [0.3.6] - 2026-12-30

### Added
- Print Screen and other keys behind Fn can be shortcuts. The app takes Print Screen from Windows when asked, and gives it back ([0e80130](https://github.com/Allied-Mastercomputer/arrodes/commit/0e80130))

### Changed
- The main window has the size of its design ([561bec1](https://github.com/Allied-Mastercomputer/arrodes/commit/561bec1))

### Fixed
- Typing a new shortcut ends when the person presses elsewhere, and the shortcuts work again ([0e80130](https://github.com/Allied-Mastercomputer/arrodes/commit/0e80130))
- The machine stays awake while it records ([eb31fcd](https://github.com/Allied-Mastercomputer/arrodes/commit/eb31fcd))
- Windows asks before a file is gone for good on a drive without a bin ([eb31fcd](https://github.com/Allied-Mastercomputer/arrodes/commit/eb31fcd))

## [0.3.5] - 2026-12-30

### Added
- One main window for recording, pictures, editing, the library and the settings ([8ba9522](https://github.com/Allied-Mastercomputer/arrodes/commit/8ba9522))
- The editor cuts, zooms, hides, writes and sets a ground, also in a video from elsewhere ([8ba9522](https://github.com/Allied-Mastercomputer/arrodes/commit/8ba9522))
- Drawings are opened, saved and saved with their layers ([8ba9522](https://github.com/Allied-Mastercomputer/arrodes/commit/8ba9522))
- The pressed keys can be moved and made larger, also while recording ([8ba9522](https://github.com/Allied-Mastercomputer/arrodes/commit/8ba9522))
- Linux: any video in the editor, drawings with layers, the pointer and clicks in recordings ([3cd78e7](https://github.com/Allied-Mastercomputer/arrodes/commit/3cd78e7))

### Changed
- An export is never more than what was recorded, and has the same choices everywhere ([8ba9522](https://github.com/Allied-Mastercomputer/arrodes/commit/8ba9522))

### Fixed
- The tools of the pressed keys and of the camera stay while the pointer is on them, and so does a card ([b1f18a6](https://github.com/Allied-Mastercomputer/arrodes/commit/b1f18a6))
- The taskbar and the desktop are not offered as apps ([3c806f8](https://github.com/Allied-Mastercomputer/arrodes/commit/3c806f8))

## [0.3.4] - 2026-12-28

### Added
- Linux: a package for Debian and Ubuntu ([c3b1e75](https://github.com/Allied-Mastercomputer/arrodes/commit/c3b1e75))
- A region over several screens is recorded whole ([1a5f2ed](https://github.com/Allied-Mastercomputer/arrodes/commit/1a5f2ed))

### Changed
- Windows have the title bar of the system ([00728bb](https://github.com/Allied-Mastercomputer/arrodes/commit/00728bb))

### Fixed
- A pause no longer moves the sound ([1a5f2ed](https://github.com/Allied-Mastercomputer/arrodes/commit/1a5f2ed))

## [0.3.3] - 2026-12-28

### Added
- Linux (Wayland), for the first time ([200d9be](https://github.com/Allied-Mastercomputer/arrodes/commit/200d9be))
- 24, 30 or 60 pictures a second ([f310c7f](https://github.com/Allied-Mastercomputer/arrodes/commit/f310c7f))

### Fixed
- Exported videos are as sharp and as even as the recording ([f310c7f](https://github.com/Allied-Mastercomputer/arrodes/commit/f310c7f))
- What is typed in a pause stays out of the video ([fe8c888](https://github.com/Allied-Mastercomputer/arrodes/commit/fe8c888))

## [0.3.2] - 2026-12-27

### Changed
- Camera, sound, keys and the rate can be changed while recording ([220db4d](https://github.com/Allied-Mastercomputer/arrodes/commit/220db4d))

## [0.3.1] - 2026-12-27

### Added
- Sound in the editor, a choice of the microphone, and looks for the pressed keys ([f79208d](https://github.com/Allied-Mastercomputer/arrodes/commit/f79208d))

## [0.3.0] - 2026-12-27

### Added
- Recording an app ([24247e2](https://github.com/Allied-Mastercomputer/arrodes/commit/24247e2))
- The editor for recordings, and a new interface ([a064bc5](https://github.com/Allied-Mastercomputer/arrodes/commit/a064bc5))
- Marks are resized and turned by their handles ([36b3dde](https://github.com/Allied-Mastercomputer/arrodes/commit/36b3dde))

### Fixed
- A recording goes on when Windows ends the capture or the sound device changes ([24247e2](https://github.com/Allied-Mastercomputer/arrodes/commit/24247e2))

## [0.2.3] - 2026-12-26

### Fixed
- The bar of a recording can always be reached, and Escape always leads out ([8749d17](https://github.com/Allied-Mastercomputer/arrodes/commit/8749d17))

## [0.2.2] - 2026-12-26

### Added
- The last moments of a screen or a region that is chosen

### Fixed
- Typing with a keyboard for Vietnamese no longer ends the app

## [0.2.1] - 2026-12-26

### Added
- Marks can be moved and removed; taking a picture and recording can be heard

### Fixed
- Play and Folder no longer end the app, and a recording stays within limits ([006f390](https://github.com/Allied-Mastercomputer/arrodes/commit/006f390))

## [0.2.0] - 2026-12-26

### Fixed
- What was found by pressing every button of every use case ([8207114](https://github.com/Allied-Mastercomputer/arrodes/commit/8207114))

## [0.1.0] - 2026-12-26

The first version.

[Unreleased]: https://github.com/Allied-Mastercomputer/arrodes/compare/v0.4.0...main
[0.4.0]: https://github.com/Allied-Mastercomputer/arrodes/compare/v0.2.3...v0.4.0
[0.3.12]: https://github.com/Allied-Mastercomputer/arrodes/compare/cffc9a4...46c7ac7
[0.3.11]: https://github.com/Allied-Mastercomputer/arrodes/compare/459de53...cffc9a4
[0.3.10]: https://github.com/Allied-Mastercomputer/arrodes/compare/301a8c4...459de53
[0.3.9]: https://github.com/Allied-Mastercomputer/arrodes/compare/012778f...301a8c4
[0.3.8]: https://github.com/Allied-Mastercomputer/arrodes/compare/7e7d1af...75d22dc
[0.3.7]: https://github.com/Allied-Mastercomputer/arrodes/compare/eb31fcd...7e7d1af
[0.3.6]: https://github.com/Allied-Mastercomputer/arrodes/compare/b1f18a6...eb31fcd
[0.3.5]: https://github.com/Allied-Mastercomputer/arrodes/compare/c3b1e75...b1f18a6
[0.3.4]: https://github.com/Allied-Mastercomputer/arrodes/compare/cf3d4fb...c3b1e75
[0.3.3]: https://github.com/Allied-Mastercomputer/arrodes/compare/220db4d...cf3d4fb
[0.3.2]: https://github.com/Allied-Mastercomputer/arrodes/compare/f79208d...220db4d
[0.3.1]: https://github.com/Allied-Mastercomputer/arrodes/compare/8e1358a...f79208d
[0.3.0]: https://github.com/Allied-Mastercomputer/arrodes/compare/v0.2.3...8e1358a
[0.2.3]: https://github.com/Allied-Mastercomputer/arrodes/compare/v0.2.2...v0.2.3
[0.2.2]: https://github.com/Allied-Mastercomputer/arrodes/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/Allied-Mastercomputer/arrodes/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/Allied-Mastercomputer/arrodes/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/Allied-Mastercomputer/arrodes/releases/tag/v0.1.0
