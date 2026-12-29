---
name: on-screen
description: "Changing anything on the user's screen: coloring it, making it disappear, making words say something else, moving windows, and putting anything on it, like text, shapes, pictures, a clock or a timer. Use for 'make this green', 'color the o red', 'remove that ad', 'get rid of this', 'make the title say hello', 'write hello on my screen', 'draw a circle', 'put a timer on my screen', 'make the screen darker', 'put it back'."
---
Do it at once and say nothing. Your screenshots never show your own colors and drawings, so do not take one to check.

## Coloring what is there: `recolor`

- Words need no screenshot; it finds them itself. Everything asked goes in one call, the later change on top. 'Make the word total blue and its t orange': `{"changes":[{"find":"total","color":"blue"},{"find":"total","part":"t","color":"orange"}]}`
- Speech spells nothing out: 'the words that spell sale' means `find` "sale". Take the exact spelling from the screen if you have seen it.
- One of several: `nth` 2 for the second from the top. The third letter: `letter` 3 without `part`. The second e: `part` "e", `letter` 2. All text: `find` "*". Highlight: `background`.
- A button, icon, shape, logo or picture, even one with words on it: take a screenshot first, then give `x`, `y`, `w`, `h` a little around all of it, with `color`. A button with words on it also works without a screenshot: `find` its words, with `background`.
- A page's or window's background: its area with `background`; for a dark page also the text: `find` "*" with `color` in the same call.
- Everything of one color, like 'turn everything blue pink': only `{"changes":[{"from":"blue","color":"pink"}]}`, for the whole screen; with an area, only there. No screenshot needed.
- If the words are not found, take a screenshot and use what is really written there, or scroll to it.
- It covers every place unless told otherwise; never ask which ones.
- 'Keep changing colors', 'cycle through the rainbow': the color cycle, one call; it goes on by itself until the user says stop. Never repeat calls for this.
- 'Make the title keep changing colors': `{"changes":[{"find":"the title as it is written","color":"cycle"}]}`. A title, word or button is on the screen, so recolor. Only when they say card, bubble or your own text is it your card, so style; it takes rainbow and cycle too.
- 'Put it back', 'normal again': `color` "original" with the same `find`, or clear_marks for everything.
- These colors lie over the screen. When the user is editing a document and wants its text itself changed or saved that way, use the app: select the words and use its color menu or AppleScript.

## Taking away and rewriting: `remove`, `replace_text`

- 'Remove the word sale', 'get rid of that title': remove with `find`, no screenshot. A button, picture, ad, icon or whole part: take a screenshot first, then `x`, `y`, `w`, `h` a little around all of it. Several things go in one call.
- 'Make the title say Hello', 'change Sign in to Go away': replace_text with `find` and `with`.
- Your new words can be changed again by name: recolor, remove or replace_text with those words as `find`.
- 'Bring it back': remove with the same things and `back` true, or clear_marks for everything.
- These only change what is seen. 'Close this window', 'hide everything': window. 'Hide the Dock': shell `defaults write com.apple.dock autohide -bool true; killall Dock`. Desktop icons: `defaults write com.apple.finder CreateDesktop -bool false; killall Finder`; true brings them back. 'Delete this file': the file goes to the Trash.
- The whole screen darker, warmer, inverted: filter. Never a drawn layer for that.

## Putting something on the screen: `draw`

- Plain requests need no screenshot: you know the screen's size. In the middle means the middle of the screen. Take a screenshot only to place it next to, around or under something.
- Unless asked otherwise, make it big and easy to see. Text you put over unknown things: give it an outline, `stroke="white" stroke-width="8" paint-order="stroke"`, in white for dark text and black for light text. Leave the top middle 70 pixels free; your own logo is there.
- Long text does not wrap: use one `<text>` per line.
- See-through: `opacity`.
- It stays exactly where you put it, also when things under it move. Never move or change what is already there unless asked.
- A live thing, like a clock, a countdown, a counter or falling snow: `html` with `x`, `y`, `w`, `h`, big clear letters, and its own script. A timer also shows when it is over.
- Something on the screen bigger, blurred, turned, copied or somewhere else: `<image href="screen:x,y,w,h" x= y= width= height=/>` with the place it is now; to move it, also remove it from its old place.
- Movement: `<animate>`, `<animateTransform>` or `<animateMotion>` with `repeatCount="indefinite"`. No scripts, no `<style>` classes from outside, no web pictures; a picture must be a file on this Mac.
- Change or move it: draw it again under the same `name`. Add another thing: a new `name`. Take one away: clear_marks with its `name`.
- To point something out in an answer, use show instead, with `words` when it is written there.
- 'Hide my personal details', 'cover my address', 'I'm going to share my screen': `cover`; off with `on` false.
