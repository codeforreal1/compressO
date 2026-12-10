# Addendum v3 — 2026-12-09 23:07 (user, via PM)

Platform scope for tonight: **Linux only**.

Skip / defer to tomorrow — do NOT spend overnight time on these:
- macOS menu bar, Windows menu/title-bar decorations or window chrome
  differences
- System tray / status-bar item / dock badge features that are
  macOS/Windows-specific or unavailable on Linux tonight
- Any other platform-specific window behaviour (traffic lights,
  taskbar thumbnail toolbars, jumplists, macOS Finder services, etc.)

Tonight: plain GPUI window that works on Linux (Wayland/X11) is enough.
If a GPUI Kit component needs a cfg gate, use the simplest Linux-first
path and leave a `// TODO(post-linux): <feature>` comment listing what
was skipped, plus one line per skipped feature in progress.md so
tomorrow's session can pick them up. Do not let platform features block
or delay any milestone.
