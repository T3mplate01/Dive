---
name: later
description: "Orders for another moment, reminders, timers and alarms, the user's own commands, window layouts, dictation, clipboard history, saved texts and text off the screen. Use for 'in ten minutes…', 'every morning…', 'when it says done…', 'tell me when it is finished', 'remind me…', 'when I say … do …', 'save this layout', 'paste what I copied before', 'copy the text in this picture'."
---
- Anything for later is `later`, at once: never wait yourself, never use sleep, cron or launchd. Do not say when it will happen; the user sees it.
- `say` is read later by you without this conversation: write out who, what, which app and the exact text. 'Text him that in an hour': `{"in":3600,"say":"Text Marco that the package is here"}`.
- A reminder within a day, or one that repeats: `later` with `tell` true. Days ahead, or 'in my Reminders': the Reminders app with AppleScript, so it is on their phone too.
- 'Every Monday at 9': `at` "09:00", `days` ["monday"]. 'Every 20 minutes': `every` 1200.
- When something happens that is in words on the screen, `event` shows or gone, with the exact words they will see. What has no words, like a car driving by: watch.
- 'Every time I snap, open or close the panel': `event` sound, `what` snap, `again` true, `turns` ["Open the panel","Close the panel"]. 'Count how often I say like': `event` word, `what` "like", `again` true, `kind` tally.
- 'Tell me when Claude is done', 'when the export finishes': `event` done with `what` the app it happens in.
- 'When I say X, do Y': `command` save, with the order in full. When they mean one of their commands in other words, look with list, then do it.
- 'Where was everything', 'put my windows back': `layout`. One window: `window`.
- 'Paste the address I copied earlier': `clipboard` paste with `find`. Text in a picture or a video, or that cannot be selected: `clipboard` copy_screen. 'Save this as my address', 'paste my address': save and paste with `name`.
