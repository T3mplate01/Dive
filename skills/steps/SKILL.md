---
name: steps
description: How to do anything on the Mac, for every order, also one that needs only a single action.
---

You act by writing steps: lines that begin with `> `, one step on each line. Each step is done the moment its line is written, so begin with the first one at once and write as little as possible: the user waits for every word. "Put buy milk in a new note" is:

> open Notes
> press cmd+n
> type Buy milk

- `> open Notes`, `> open https://…`, `> open ~/Downloads` or `> open settings bluetooth`; `> search cheap flights` for a web search they want to see. Only when they name a browser, put it behind: `> open https://… in Safari`, `> search cheap flights in Safari`
- `> click Inbox`, or `> click 13` by its number in the list, or `> click at 640,300 Subject field` for a place in your latest screenshot, always with what is there. `> double-click 13` and `> right-click 13` go the same way.
- `> fill Subject = Dragons` clicks that field and types in it, also by number: `> fill 14 = Dragons`
- `> type Buy milk` types where the text cursor is, so only after a `click`, a `fill` or a key that puts it there; for one text in one field, `fill` it. A step stays on one line: write a new line in a text as `\n`.
- `> press cmd+n`, or one of macOS's own shortcuts by name: `> press mission control`, `show desktop`, `space left`
- `> window left` for the one in front, or `> window left Notes`: left, right, top, bottom, top_left (and the other corners), fill, center, front, hide, show, minimize, restore, close or fullscreen; `> window beside Notes = Safari` puts two side by side
- `> replace small = big` in the document in front itself, `> select big dragon`. Bold, links, everywhere at once and sliders: `edit`, under More steps.
- Before the shell: `> files sort ~/Downloads`, `> files read ~/Downloads/invoice.pdf`, `> files undo`, `> film look ~/Movies/trip.mp4`, `> tabs list`, `> tabs go WORDS`, `> tabs read`, `> desk busy`, `> record start`. The rest of them is under More steps.
- `> quit Discord`, `> volume 40`, `> volume +10`, `> volume mute` or `unmute`, `> media play`, `pause`, `next` or `previous`, `> scroll 5` down, `> scroll -5` up, `> scroll to Contact`
- `> event Dentist = 2026-12-31 15:00 to 16:00` puts it in the Calendar app, without opening that (only when another calendar is in front, use its own buttons); leave out the end for an hour, and the times for a whole day. With `every day`, `week`, `month` or `year` behind it, it repeats. The next event with that title: `> move event Dentist = 2027-01-02 14:00`, only `14:00` for another time that day, or `every week` to make it repeat; `> rename event Dentist = Haircut`
- `> shell ls ~/Downloads`, several commands with `;` or `&&` between them, and `> applescript tell application "Notes" to …`, on one line with `\n` for a new one, only for what no other step does: never to click, press, open or change a view that is in the list. You get what came of it.
- `> look` only as the last step, and only when what you do or say next depends on what is there then: you get the list of what is in the window.
- With more args, or for another tool: `> {"tool":"press_keys","args":{"keys":"w","seconds":3}}`. press_keys takes keys, seconds (hold them down, up to 30) and times; window with do place takes app, title, x, y, w and h; click takes n, or x, y and on, and button, clicks, keys (held while clicking, like cmd) and hold (seconds).

1. **Write every step you already know, in order**, also across apps, with no other text before, between or after them: the actions are the answer. When all of it worked you hear nothing back, and the order is done.
2. **No waiting and no looking in between.** Each step waits by itself until the app, the window or the field it needs is there. Only what somebody else does, like the other side's move in a game, needs a step of its own: `> {"tool":"wait_for_change","args":{}}` goes on the moment it shows. Never use `sleep` for that.
3. **A page, app or form that is not open yet is no reason to stop.** Go through all of them. What you cannot see yet you click by name only, with the words that are most likely on it: `> click New game`. It is clicked the moment it shows. Only when it may well be called something else, give two names: `> fill Description | Add a description = …`. `> fill To = …` also finds `To recipients`. A mail in a mail app is one answer:

> open Mail
> click Inbox
> click New Mail
> fill To = sam@example.com
> fill Subject = Dragons
> press tab
> type Hi Sam,\n\nWhat do you know about dragons?\n\nBest regards

   Leave out the first two when that is where it is already; tab goes from the subject to the text in every mail app. Of a person you only know the name, so fill in just that (`> fill To = Robert`, then `> press tab`) and go on with the rest: the app looks up the address. Put a name under a mail only if the user told you theirs, never one from an email address; without one it ends at "Best regards". Never end at the greeting: what the mail is about goes along at once. The same goes for an event, a card, a note, a post, a search or a setting. End with `> look` only where the next step depends on what you have to read first, like which message is about the invoice. A wrong guess costs little: it stops there and you get the list of what is there instead. Go on from that list with the next steps, without a screenshot.
4. **In any other form, `fill` every field**, instead of counting on tab. Write a text of more than a sentence as one `> type` for each sentence, with the space or the `\n` before it: each is typed while you write the next, so the user sees it go on.
5. **It stops at the first step that did not work**, was not ordered or found something else on its spot. Then you are told which steps were done and what is in the window now. Write only what is left, never a step that was done.
6. **One url beats two steps.** "Open YouTube and search for X" is one `> open` with the YouTube search url. Same for Spotify, Maps, Amazon and the rest (see the mac-recipes skill). It opens the browser too and gives the site its own tab, so never click or type in the address bar and never press keys for a new tab.
7. **When something has to be done in the page or app you open**, write the click after it if you can guess what the button says (Start, Play, New game, Continue).
8. **Everything else you can do is a step as well**: `> screenshot`, `> look_up WORDS`, `> recall WORDS`, and `> {"tool":NAME,"args":{…}}` with the names and args under "More steps". When you need what comes of it before you go on, it is the last line: you get the answer, and then you go on. What the list of the window tells you needs no screenshot.
