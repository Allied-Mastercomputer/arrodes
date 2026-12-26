# Scope

Priority: the recorder features below come first; the QA team's daily needs are part of the same 1.0.
Windows 1.0 is done when every stage from 1 to 4 is in. Each stage ends with a build people can use.

## 0. Trial on a real Windows machine

Recording:
- 30 minutes with microphone and system sound, key presses and clicks drawn in; sound stays in step;
- the app is killed while recording: the video up to then still plays;
- a 3-minute video fits 20 MB and small text can be read;
- measured: CPU, memory, size of the program.

Interface:
- a region is picked on each of two or three monitors of the same scale, the team's usual desk; then on a laptop at 150%
  with a large monitor at 100%, which fewer people have but which must work too;
- arrows draw smoothly; Vietnamese input works in a text label;
- tray and global hotkeys run beside GPUI; CPU is near zero while the app sits in the tray;
- a screenshot keeps the hover state and the pointer of the moment the hotkey was pressed.

## 1. Recorder core

Screen, region and window, for pictures and video; microphone and system sound; key presses and clicks drawn into the
video, with a quick way to hide keys while a password is typed; pointer highlight; pointer in screenshots; pause;
hotkeys; tray; portable program.

Several monitors, the normal case:
- picking a region dims every monitor; the toolbar shows on the one with the pointer;
- a whole-screen capture takes the monitor with the pointer; a given one, or all of them in one picture, can be chosen;
- a picture may span monitors; a video stays on one;
- while a whole monitor is recorded, the recording bar moves to another one;
- a monitor unplugged while it is recorded ends the recording and keeps the video.

## 2. Marking up pictures

Line, rectangle, arrow, text, colour, text size, blur, undo; open a picture from disk; join several pictures. The
clipboard holds the picture right after capture, and the marked-up one once the person leaves the editor.

## 3. Video out

Trim; GIF; resolution and frame rate; one button that fits the chat upload limit (20 MB by default, can be changed);
the finished video is on the clipboard.

## 4. The rest of the recorder

Replay (save the last 30 to 60 seconds); steps (one picture per action, with Markdown); webcam.

## After Windows 1.0

Recording two or more monitors into one video: rarely needed, and it has to join the pictures of several captures.

## 5. Linux

GNOME on Wayland first. The system asks before the first recording, and drawing key presses needs an extra permission.

## Left out

Live streaming, uploads to video and picture hosts, AVI, a large set of languages. Vietnamese is the default, with
English beside it.

## Technology

| Part | Windows | Linux |
|---|---|---|
| Interface | GPUI through `gpui-kit`, exact version | the same |
| Screen | Windows Graphics Capture | portal and PipeWire |
| Encoding | Media Foundation, H.264 and AAC | GStreamer |
| Sound | WASAPI | PipeWire |
| Hotkeys | system hotkeys | portal |
| Key presses and clicks | system hooks | `/dev/input` |

Capture and encoding run on their own threads, so a slow interface never drops a frame.
