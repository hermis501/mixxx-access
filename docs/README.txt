Mixxx Access
============

Mixxx Access makes the free DJ software Mixxx usable with a screen reader
on Windows. It adds:

- Keyboard shortcuts for DJ work (play, cue, sync, loops, hotcues, volume,
  EQ, filter, crossfader, key, library, Auto DJ, samplers, effects,
  recording) that work while Mixxx is in front.
- Spoken feedback: what you changed, plus changes happening in Mixxx
  (playing, paused, sync, loops, hotcues, track loaded, time left at the
  end of a track, clipping, Auto DJ, recording, broadcasting).
- Information on demand: deck status, track title, time, tempo and key,
  the track selected in the library, hotcues, effects.
- Manual beatmatching: exact BPM of every deck, and how far the current
  deck's tempo and beats are from the other deck, with which way to adjust.
- Beat grid editing by ear: hear the grid as clicks, move it, change its
  tempo, measure the playhead against it.
- Screen reader names and values for Mixxx's on-screen controls, and
  keyboard navigation of them with Tab and the arrow keys. Fields in Mixxx's
  dialogs, such as Preferences, get proper names too.

Speech goes through NVDA when it is running, otherwise through the Windows
voice. Mixxx itself is not modified in any way.


Requirements
------------

- Windows 10 or 11, 64-bit.
- Mixxx 2.5 (tested with 2.5.6), installed normally.
  Download: https://mixxx.org/download/
- Optional: NVDA screen reader. Other screen readers can use the keyboard
  navigation and control names; spoken announcements then use the Windows
  voice.


Installing
----------

Run the setup program and follow the steps. Setup finds Mixxx
automatically; only if it can't, it asks where mixxx.exe is.

There is nothing else to set up: announcements and keyboard navigation of
Mixxx's controls are always on, and Mixxx Access follows every deck Mixxx
has (2, or 4 when Mixxx shows four decks).

There is also a portable zip: unpack it anywhere and run mixxxaccess.exe.
Keep the folder structure as it is (the plugins folder must stay next to
mixxxaccess.exe). The portable copy keeps its settings (config.toml) and
logs (the logs folder) in its own folder, so it can live on a USB stick
and leaves nothing on the PC. The empty file portable.dat next to
mixxxaccess.exe switches this on; delete it to use the normal settings in
%APPDATA% instead. Unpack the zip to a folder you can write to (not
Program Files).


Starting
--------

Start "Mixxx Access" from the Start menu (or the desktop shortcut). Do not
start Mixxx yourself: Mixxx Access starts Mixxx for you, with its plugin
enabled. When everything is ready you hear "Mixxx Access ready". When you
close Mixxx, Mixxx Access closes too.

The first time Mixxx runs it shows some setup dialogs (music library
folder, sound device). They are standard dialogs your screen reader can
read. Mixxx may also ask "Allow Mixxx to hide the menu bar?"; answering it
once (and unticking "Ask me again") stops the question.


Keys
----

All Mixxx Access shortcuts use Ctrl+Alt (sometimes with Shift) and only
work while a Mixxx window is in front. The key editor (Ctrl+Alt+Shift+F12,
or "Mixxx Access settings" in the Start menu) lists every function with its
keys, also the ones without a key yet; it changes keys and gives any
function a key. Key help (Ctrl+Alt+F12) says what each key does when you
press it.
The most important ones:

  Ctrl+Alt+1 to 4       choose the current deck
  Ctrl+Alt+P            play / pause
  Ctrl+Alt+C            cue; hold it to play from the cue point until
                        you let go
  Ctrl+Alt+Space        deck status (playing, time left, tempo, key)
  Ctrl+Alt+I            track title and artist
  Ctrl+Alt+T            remaining time (the elapsed time, and the
                        elapsed and total time, "0:20 of 3:45", can get
                        keys in the key editor)
  Ctrl+Alt+Page Up/Down volume
  Ctrl+Alt+F1 to F4     hotcues (Shift to clear)
  Ctrl+Alt+O            load the track selected in the library
  Ctrl+Alt+Shift+I      say the track selected in the library
  Ctrl+Alt+Q            stop speech
  Ctrl+Alt+A            announcements on / off
  Ctrl+Alt+F12          key help: while on, every key says what it does
                        instead of doing it
  Ctrl+Alt+Shift+F12    key editor

Mixxx's own keyboard shortcuts keep working.


Library
-------

  Ctrl+Alt+F11             go to the library search field
  Ctrl+Alt+Shift+F11       go to the track list
  Ctrl+Alt+Shift+I         say the selected track: title, artist, BPM, key,
                           length and its position in the list
  Ctrl+Alt+Shift+O         listen to the selected track in your headphones
                           (Mixxx's preview deck); press again to stop
  Ctrl+Alt+O               load the selected track to the current deck
  Ctrl+Alt+Shift+1 to 4    load the selected track to deck 1 to 4
  Ctrl+Alt+Shift+Q         add the selected track to the Auto DJ queue
  Ctrl+Alt+D               add it to the top of the queue (plays next)

In the track list, the arrow keys move between tracks and your screen
reader reads the columns as usual.


Auto DJ
-------

  Ctrl+Alt+Shift+A         Auto DJ on or off
  Ctrl+Alt+F10             fade to the next track now
  Ctrl+Alt+Shift+F10       skip the next track in the queue
  Ctrl+Alt+Shift+U         shuffle the queue

Auto DJ plays the tracks in its queue (Library, Auto DJ) and switches
itself off when the queue is empty. Switching it on with an empty queue
does nothing; Mixxx Access tells you. When both decks are playing, Mixxx
explains in a dialog why Auto DJ can't start.


Hotcues 5 to 8 and markers
--------------------------

  Ctrl+Alt+F5 to F8        hotcues 5 to 8 (Shift to clear)
  Ctrl+Alt+F9              say which hotcues are set, with their times
  Ctrl+Alt+5 to 8          intro start, intro end, outro start, outro end:
                           sets the marker, or jumps to it when it is set
  Ctrl+Alt+Backspace       clear the marker you last set or jumped to (also
                           removes a loop made with Ctrl+Alt+[ and ])

Mixxx's track analysis usually sets the intro start and outro end already.


Loops, beat jumps, nudging
--------------------------

  Ctrl+Alt+L               loop (Shift: reloop)
  Ctrl+Alt+Shift+Comma,    halve or double the loop size
    Shift+Period
  Ctrl+Alt+[, Ctrl+Alt+]   loop in, loop out at the current position
  Ctrl+Alt+Comma, Period   beat jump back or forward
  Ctrl+Alt+Slash           double the beat jump size (Shift: halve it)
  Ctrl+Alt+Y               quantize on / off
  Ctrl+Alt+Shift+Y         slip mode on / off
  Ctrl+Alt+Shift+P         play from the cue point

These work while you hold the key, like the buttons of a DJ controller:

  Ctrl+Alt+; and '         nudge slower / faster (bend the tempo to line up
                           the beats by ear)
  Ctrl+Alt+Shift+; and '   fast rewind / fast forward; the time is spoken
                           when you let go
  Ctrl+Alt+Shift+[         loop roll: the track keeps running underneath
                           and continues when you let go
  Ctrl+Alt+Shift+]         reverse roll (censor)

The tempo keys Ctrl+Alt+R and Ctrl+Alt+Shift+R repeat while held.
The punctuation keys are named after the US keyboard; on other layouts
they are the keys in the same places.


Mixer
-----

  Ctrl+Alt+Z, X, V         low, mid, high up (Shift: down)
  Ctrl+Alt+Shift+D         low kill on / off
  Ctrl+Alt+F               filter up (Shift: down)
  Ctrl+Alt+Shift+\         filter back to the center
  Ctrl+Alt+Shift+End       quick effect (filter) on / off
  Ctrl+Alt+M               crossfader right (Shift: left)
  Ctrl+Alt+\               crossfader to the center
  Ctrl+Alt+Home, End       headphone mix toward main / toward cue
  Ctrl+Alt+Shift+Home      split cue on / off (cue in one ear, main in the
                           other)


Key and tempo
-------------

  Ctrl+Alt+Plus, Minus     key up or down by a semitone
  Ctrl+Alt+Shift+Minus     reset the key
  Ctrl+Alt+Shift+Plus      match the key to the other deck
  Ctrl+Alt+Shift+0         reset the tempo
  Ctrl+Alt+B               say tempo and key

The tempo keys Ctrl+Alt+R and Ctrl+Alt+Shift+R say the new tempo with two
decimals (120.06 BPM), small enough for matching by hand.


Beatmatching by hand
--------------------

Mixxx's sync matches tempos for you. To match by ear and by numbers
instead:

  Ctrl+Alt+Shift+Backspace say the exact BPM of the current deck
  Ctrl+Alt+Shift+Left,     say the exact BPM of deck 1, 2, 3, 4
    Right, Up, Down
  Ctrl+Alt+Shift+N         compare the current deck with the other deck
  Ctrl+Alt+Shift+H         beatmatch monitor on / off

The comparison is made against another deck with a track, preferring a
playing one, the loudest if several play. It says the tempo difference and,
when both decks play, how far apart the beats are, for example:

  "Against deck 2: 0.12 BPM faster, slow down. Beats 25 milliseconds
  ahead, nudge slower"

Fix the tempo first with Ctrl+Alt+Shift+R / Ctrl+Alt+R, then line up the
beats with the nudge keys (Ctrl+Alt+; slower, Ctrl+Alt+' faster). Beats
within 10 milliseconds count as aligned (changeable in the key editor,
Settings). A track at about half or double
the other's tempo is compared beat for every other beat.

The monitor repeats a short version every 1.5 seconds (also in Settings)
("slow down 0.12",
"ahead 25", "behind 17") while you adjust, says "in sync" once when you are
done, and speaks again if the beats drift apart. Press Ctrl+Alt+Shift+H
again to stop it. It follows the deck that was current when you started it.


Samplers, effects, recording, microphone
----------------------------------------

  Ctrl+Alt+Shift+5 to 8    play sampler 1 to 4 from the start
  Ctrl+Alt+Shift+9         stop all samplers
  Ctrl+Alt+Enter           effect unit 1 on or off for the current deck
  Ctrl+Alt+Shift+Enter     effect unit 2 on or off for the current deck
  Ctrl+Alt+Shift+F9        say what is in the effect units
  Ctrl+Alt+`               next effect in effect unit 1 (Shift: unit 2);
                           the new effect is spoken ("Effect unit 1 slot
                           1: Echo")
  Ctrl+Alt+Shift+C         recording on or off
  Ctrl+Alt+Shift+E         live broadcasting on or off
  Ctrl+Alt+Shift+S         microphone (talkover) on or off

Choose the effects themselves with the effect choosers in Mixxx's window
(see "Using Mixxx's on-screen controls"). The microphone key needs a
microphone input set up in Mixxx's preferences (Sound Hardware, Input);
without one, Mixxx Access tells you so.


Warnings
--------

Mixxx Access speaks these on its own. Messages about the selected deck
leave out its number ("Playing", "Loop 4 beats"); other decks are named
("Deck 2 playing").

- "One minute left" when a playing track reaches its last minute, and
  "30 seconds left" when Mixxx's end-of-track warning starts (its time is
  set in Mixxx's preferences, Waveforms). Each is said once per track,
  even when a loop runs near the end, and only for decks whose volume
  fader is up. The time of the first warning can be changed, or the
  warning switched off, in the key editor's Settings.
- "Clipping" (the selected deck), "Deck 2 clipping" or "Main output
  clipping" when the level is too high. Said once, and again only after
  30 seconds without clipping (also in Settings). Turn down the gain of
  that deck.

Every one of these, and every other text Mixxx Access speaks, can be
reworded or switched off in the key editor's Announcements.
- Auto DJ, recording, live broadcasting (on, off, connected, failed to
  connect) and microphone on or off, and samplers starting and stopping.


Beat grid editing
-----------------

Mixxx's automatic analysis sometimes puts the beat grid in the wrong place
or gets the tempo slightly wrong; sync, quantize and loops then go off the
beat. These keys let you check and fix the grid by ear, on the current deck:

  Ctrl+Alt+G               grid clicks on / off
  Ctrl+Alt+W               move the grid 5 milliseconds later
  Ctrl+Alt+Shift+W         move the grid 5 milliseconds earlier
  Ctrl+Alt+J               grid tempo 0.01 BPM faster
  Ctrl+Alt+Shift+J         grid tempo 0.01 BPM slower
  Ctrl+Alt+Shift+G         put a beat exactly at the current position
  Ctrl+Alt+9, Ctrl+Alt+0   halve or double the BPM (common analysis error)
  Ctrl+Alt+Shift+B         tap the tempo (at least 4 taps), result is spoken
  Ctrl+Alt+Shift+T         how far the playhead is from the grid, in
                           milliseconds ("On the beat" when it is on it)
  Ctrl+Alt+U               undo the last grid change
  Ctrl+Alt+Shift+K         grid lock on / off, protects a finished grid

How to work:

1. Load the track, choose its deck, turn on the deck's headphones
   (Ctrl+Alt+H) and press Ctrl+Alt+G. Mixxx's Metronome effect now clicks
   exactly on the grid, mixed into that deck only.
2. Play the track. If the BPM is half or double what you hear, fix that
   first with Ctrl+Alt+9 or Ctrl+Alt+0.
3. Clicks always a bit before or after the kicks: move the grid with
   Ctrl+Alt+W (later) or Ctrl+Alt+Shift+W (earlier). The total movement is
   spoken. Hold the key to move further.
4. Clicks fine at the start but drifting away later in the track: change the
   grid tempo with Ctrl+Alt+J or Ctrl+Alt+Shift+J, then move the grid again
   if needed.
5. Ctrl+Alt+G turns the clicks off; Ctrl+Alt+Shift+K locks the grid.

Alternative: pause exactly on a kick (for example with a hotcue) and press
Ctrl+Alt+Shift+G to put a beat there.

The clicks use a free slot of effect unit 4, which is put back as it was
when the clicks are turned off. If Mixxx is closed while they are on, they
are turned off on the next start. If Mixxx Access says the Metronome effect
is not available, enable it in Mixxx's preferences under Effects.


Using Mixxx's on-screen controls
--------------------------------

These keys work in Mixxx's window:

  Tab, Shift+Tab           move between controls
  Ctrl+Tab, Ctrl+Shift+Tab jump between areas: toolbar, waveforms, deck 1,
                           mixer, deck 2, effects, samplers, microphones
                           and auxiliary inputs, library
  Space or Enter           press the focused button
  Shift+Space, Shift+Enter long press (hold) the focused button, for example
                           sync: a press syncs once, a long press turns on
                           sync lock
  Arrow keys               move the focused knob or slider a little
  Page Up, Page Down       move it more
  Home, End                move it to the end
  Shift+F10                hotcue menu (on a hotcue button)

Your screen reader announces the name and value of each control, and value
changes while a control has focus.

The effect choosers ("Effect unit 1 slot 2 effect"), the quick effect
choosers, the library search field, sidebar and track list are all on the
Tab path. In an effect chooser, the arrow keys choose an effect.

Mixxx Access is made for Mixxx's standard skin, LateNight, and also names
the controls of the Tango and Deere skins. Four decks: switch them on with
the "Toggle 4 Decks" button; decks 3 and 4 are then named and followed like
decks 1 and 2.


Key editor
----------

Press Ctrl+Alt+Shift+F12 in Mixxx, or use "Mixxx Access settings" in the
Start menu. It works like the action list of REAPER:

  Filter                   type words to find functions; they are matched
                           against the name, the category, the shortcut and
                           the function id ("loop 4", "sampler 3",
                           "ctrl+alt+p")
  Category                 show one category only
  Functions                every function, with its shortcuts. Functions
                           without a key are listed too. Down arrow in the
                           filter moves here.
  Shortcuts of the
  selected function        the keys of the selected function
  Add shortcut... (Enter)  press the new key combination in the first field;
                           Mixxx Access says which function has it now. Or
                           tick Ctrl, Alt, Shift, Windows and choose the key.
                           For deck functions, "Deck" ties the key to one
                           deck ("Play / pause, deck 2") instead of the
                           current deck.
  Delete shortcut (Delete) removes the key chosen in the shortcuts list
  Reset to default         gives the function its built-in keys back
  Run                      does the function now, in Mixxx
  Reset all shortcuts...   all functions back to the built-in keys
  Announcements...         change or silence what Mixxx Access says (below)
  Settings...              warning times and beatmatching (below)
  Import keys...           keys from a file (below)
  Export keys...           saves your keys to a file
  Open settings file       opens config.toml in Notepad
  Close (Escape)

Changes are saved at once and work at once. A key that another function has
is moved after you agree. Keys Windows or your screen reader need (such as
Ctrl+Alt+N and Ctrl+Alt+arrows for NVDA) are refused. A key without Ctrl,
Alt or Windows is allowed after a warning: while Mixxx is in front it then
only does the Mixxx Access function, so it no longer types in Mixxx.

Announcements lists every message Mixxx Access speaks, with a filter and
categories like the functions list. For the selected message:

  Speak this message       untick it and the message is never said
  Text                     the words to say. Words in braces are filled in:
                           {deck} with the deck number, {time} with a time
                           and so on; the field's name lists the ones the
                           message has. Leave out what you don't need to
                           hear: "Loaded. {track}" can become "{track}".
  Text when the number is 1
                           for messages with a count ("1 second left")
  Save text (Enter)        keeps the new text
  Listen                   says the text with example values
  Reset to default         the built-in text, spoken again
  Reset all announcements...

Messages about a deck are written for the selected deck ("Playing"). For
another deck, the message "Another deck than the selected one" puts the
number in front: "Deck {deck} {message}" gives "Deck 2 playing".

Export keys saves your key changes to a file of your choice, and, if you
want, your settings and announcements too. Import keys reads such a file
(also someone's whole config.toml) and asks how to use it:

  Yes      replace your keys: the file's changes, everything else built-in
  No       add the file's keys to yours. Keys another function of yours has
           move only if you agree; keys Windows or the screen reader need
           are skipped.
  Cancel   import nothing

Custom keys from the file are added unless you already have that key.
Imported settings and announcements replace only the ones the file names.
Use it to move your keys to another computer, or to share them.

Settings has four numbers; OK saves them, Defaults fills in the built-in
values:

  First time warning       seconds before the end of a track for the first
                           warning, 60 ("One minute left"); 0 switches it
                           off. Mixxx's own end-of-track warning stays.
  Say clipping again       after this many seconds without clipping, 30
  Beatmatch monitor        speaks every this many seconds, 1.5
  Beats count as aligned   within this many milliseconds, 10


Settings
--------

Each Windows user has a settings file:

  %APPDATA%\MixxxAccess\config.toml

(The portable copy has it next to mixxxaccess.exe instead.)

It is created on the first start and holds only what you changed: the Mixxx
location; in [shortcuts], the functions whose keys differ from the
built-in ones; in [settings] and [announcements], what you changed in the
key editor's Settings and Announcements. Everything else comes from Mixxx Access itself, so better
keys in later versions reach you. Settings files of versions before 1.0
held a copy of every key; they are converted once, and the old file is kept
as config.toml.bak.

Advanced users can also edit the file by hand ("Open settings file" in the
key editor). Its last part explains [[keys]] entries, which bind a key to
any Mixxx control, also ones Mixxx Access has no function for. Restart
Mixxx Access after editing the file by hand. To go back to the defaults,
delete the file; it is created again on the next start.


Troubleshooting
---------------

- "Mixxx Access is already running": it is already running, or did not
  close properly. Close Mixxx, or end mixxxaccess.exe in Task Manager.
- "Mixxx is running. Please close it first.": Mixxx was started on its own
  (without Mixxx Access). Close it and start Mixxx Access instead.
- "... is not supported by this version of Mixxx Access" or "... did not
  load the Mixxx Access plugin": your Mixxx version is newer than this
  Mixxx Access supports (usually after a Mixxx update). Mixxx still works
  normally, without Mixxx Access; check for a Mixxx Access update.
- Keys do nothing: make sure a Mixxx window is in front. Ctrl+Alt+F12 tells
  you whether a key is a Mixxx Access key.
- "hotkeys are used by another program": another program already uses
  those keys. Give the functions other keys in the key editor.
- Logs, useful when reporting a problem:
    %LOCALAPPDATA%\MixxxAccess\logs\app.log     (Mixxx Access)
    %LOCALAPPDATA%\MixxxAccess\logs\plugin.log  (the plugin inside Mixxx)
  The portable copy has them in the logs folder next to mixxxaccess.exe.
- After a Mixxx update, Mixxx Access may need an update too: the plugin
  must match the Qt version that Mixxx is built with.


Uninstalling
------------

Use "Uninstall Mixxx Access" in the Start menu, or Settings > Apps.
The uninstaller removes all program files and asks whether to remove your
settings and logs as well. Mixxx itself and your Mixxx library are never
touched.

The portable copy has no uninstaller: close it and delete its folder. Its
settings and logs are in that folder too.


Privacy
-------

Mixxx Access talks to its plugin inside Mixxx over a local connection on
this computer only (127.0.0.1), protected by a random password per session.
Nothing is sent over the internet.


Third-party components
----------------------

- NVDA Controller Client (nvdaControllerClient.dll), from the NVDA project
  by NV Access, licensed under the GNU LGPL 2.1. See
  licenses\nvdaControllerClient-LGPL-2.1.txt.
- The plugin uses the Qt libraries that come with Mixxx; it does not ship
  its own copy of Qt.
