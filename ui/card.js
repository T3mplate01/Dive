// Skydive's reply card, copied from OpenAI's launch video frame by frame (60 fps):
// a white circle fades in out of a blur with a black dot growing inside it, then the card widens to the
// right while letters arrive one at a time behind the dot. When the text is done the dot slips out of the
// card as a small round tail, and when it is dismissed the card is wiped away from left to right.
(function () {
  const css = `
.card{position:absolute;left:0;top:0;--bg:rgba(255,255,255,.96);--fg:#111114;font:400 var(--size,16px)/1.33 -apple-system,BlinkMacSystemFont,"SF Pro Text",sans-serif;letter-spacing:-.01em;color:var(--fg);-webkit-font-smoothing:antialiased;pointer-events:auto;cursor:default}
.card .body{position:absolute;left:0;top:0;background:var(--bg);overflow:hidden;box-shadow:0 0 0 .5px rgba(0,0,0,.07),0 4px 14px rgba(22,27,45,.17);transition:background-color .24s cubic-bezier(.22,.82,.22,1)}
.card .flow{position:absolute;white-space:pre-wrap;overflow-wrap:break-word;width:max-content;user-select:text;-webkit-user-select:text}
.card .rest{color:transparent}
.card .dot,.card .tail{position:absolute;left:0;top:0;border-radius:50%;will-change:transform}
.card .dot{background:var(--fg);transition:background-color .3s}
.card .tail{background:var(--bg);box-shadow:0 0 0 .5px rgba(0,0,0,.07),0 3px 10px rgba(22,27,45,.15);transition:background-color .24s cubic-bezier(.22,.82,.22,1)}
.card .x{position:absolute;left:-7px;top:-7px;width:18px;height:18px;padding:0;border:0;border-radius:50%;background:#e8e8ed;color:#3a3a3c;box-shadow:0 1px 4px rgba(0,0,0,.25);font:600 10px/18px -apple-system,sans-serif;text-align:center;cursor:pointer;opacity:0;transition:opacity .15s,background-color .12s,transform .12s;z-index:2}
.card.rb .body,.card.rb .tail{background:linear-gradient(90deg,#d3222c,#e06c00,#b98a00,#1a8f45,#1d5fe0,#5b3fd6,#a52bd0)}
.card.cb .body,.card.cb .tail,.card.cf .dot{animation:card-cycle 9s linear infinite;animation-delay:var(--at)}
.card.cf .flow{animation:card-ink 9s linear infinite;animation-delay:var(--at)}
.card.rf .txt{background:linear-gradient(90deg,#d3222c,#e06c00,#b98a00,#1a8f45,#1d5fe0,#5b3fd6,#a52bd0);-webkit-background-clip:text;color:transparent}
@keyframes card-cycle{0%,100%{background-color:#d3222c}16%{background-color:#c96200}33%{background-color:#1a8f45}50%{background-color:#0d8a94}66%{background-color:#1d5fe0}83%{background-color:#8a35d0}}
@keyframes card-ink{0%,100%{color:#d3222c}16%{color:#c96200}33%{color:#1a8f45}50%{color:#0d8a94}66%{color:#1d5fe0}83%{color:#8a35d0}}
.card:hover .x,.card .x:focus-visible{opacity:1}
.card .x:hover{background:#f5f2ff;transform:scale(1.05)}.card .x:active{transform:scale(.92)}
@media(prefers-reduced-motion:reduce){.card *{animation:none!important;transition:none!important}}`;
  if (!document.getElementById("card-css")) {
    const s = document.createElement("style");
    s.id = "card-css";
    s.textContent = css;
    document.head.append(s);
  }
  const IN = 65, GROW = 180, SWEEP = 40, LEAD = 1, RATE = 170, END_WAIT = 90, END = 220, WIPE = 160;
  const ease = t => 1 - Math.pow(1 - Math.min(1, Math.max(0, t)), 3);
  const lerp = (a, b, t) => a + (b - a) * t;

  window.makeCard = function (parent, opts) {
    const o = Object.assign({ max: 520, calm: false, close: false, onClose: null }, opts);
    // Measured at 16 px; everything grows along with the letters.
    let PX, PY, LH, H, D, AFTER, PAD_DOT, GAP, max;
    const el = document.createElement("div");
    el.className = "card";
    el.setAttribute("role", "status");
    el.innerHTML = '<div class="body"><div class="flow"><span class="txt"></span><span class="rest"></span></div></div><i class="tail"></i><i class="dot"></i>' + (o.close ? '<button class="x" aria-label="Close" tabindex="-1">✕</button>' : "");
    parent.append(el);
    const body = el.querySelector(".body"), flow = el.querySelector(".flow"), txt = el.querySelector(".txt"), rest = el.querySelector(".rest"), dot = el.querySelector(".dot"), tail = el.querySelector(".tail");
    if (o.close) el.querySelector(".x").onclick = e => { e.stopPropagation(); card.wipe(); o.onClose && o.onClose() };
    function sized(px) {
      [PX, PY, LH, D, AFTER, PAD_DOT, GAP] = [12, 7.8, 21.3, 15, 3, 7.5, 9.5].map(v => v * px / 16);
      H = PY * 2 + LH;
      max = Math.min(o.max * px / 16, Math.max(o.max, innerWidth - 80));
      el.style.setProperty("--size", px + "px");
      flow.style.left = PX + "px";
      flow.style.top = PY + "px";
      flow.style.maxWidth = max - 2 * PX + "px";
    }
    sized(16);
    // n counts letters passed by the dot; it starts just before the first letter so the dot sweeps across it first.
    let target = "", n = -LEAD, final = false, born = 0, doneAt = 0, wipeAt = 0, last = 0, gone = false;
    let w = H, h = H, lastX = 0, lastY = LH / 2;
    const range = document.createRange();
    // Where letter i of the laid-out text starts, and its line's middle, relative to the text.
    function at(i, fr) {
      const a = txt.firstChild, b = rest.firstChild, la = a ? a.length : 0;
      const node = i < la ? a : b, k = i < la ? i : i - la;
      if (!node || k >= node.length) return null;
      range.setStart(node, k);
      range.setEnd(node, k + 1);
      const r = range.getBoundingClientRect();
      return { x: r.left - fr.left, w: r.width, y: r.top - fr.top + r.height / 2 };
    }
    const card = {
      el,
      // Text so far; final once the whole reply is in. A reply that changes earlier text rewinds to where it differs.
      write(text, isFinal) {
        let k = 0;
        while (k < target.length && k < text.length && target[k] === text[k]) k++;
        if (k < target.length) n = Math.min(n, k);
        target = text;
        final = !!isFinal;
        if (!born) born = performance.now();
        if (o.calm) n = target.length;
      },
      wipe(now) { if (o.calm) { gone = true; el.remove(); return } if (!wipeAt) wipeAt = now || performance.now() },
      style(bg, fg, px) {
        if (px) sized(px);
        const own = v => v === "rainbow" || v === "cycle";
        for (const [name, on] of [["rb", bg === "rainbow"], ["cb", bg === "cycle"], ["rf", fg === "rainbow"], ["cf", fg === "cycle"]]) el.classList.toggle(name, on);
        // Every card is at the same point of the round.
        el.style.setProperty("--at", -(Date.now() % 9000) + "ms");
        el.style.setProperty("--bg", own(bg) || !bg ? "rgba(255,255,255,.96)" : bg);
        el.style.setProperty("--fg", own(fg) ? "#5b3fd6" : fg || (own(bg) ? "#fff" : "#111114"));
      },
      get gone() { return gone },
      get text() { return target },
      // The whole reply is in, though it may still be writing itself out.
      get full() { return final },
      get done() { return final && n >= target.length },
      // Nothing left to animate: written, its tail settled, and not being wiped.
      get still() { return gone || (!wipeAt && doneAt > 0 && performance.now() - doneAt > END_WAIT + END + 40) },
      // Width and height including the tail, for sizing the window around it.
      size() { return { w: Math.ceil(w + GAP + D + 2), h: Math.ceil(Math.max(h, H)) } },
      // How big the finished card will be, so its owner can place it and make room before it has grown.
      box(text) {
        const m = flow.cloneNode(false);
        m.style.visibility = "hidden";
        m.textContent = text;
        body.append(m);
        const width = m.offsetWidth, height = m.offsetHeight;
        m.remove();
        return { w: Math.min(max, width + 2 * PX), h: Math.max(H, height + 2 * PY) };
      },
      measure(text) { return card.box(text).w },
      step(now) {
        if (gone || !born) return;
        const dt = Math.min(64, now - (last || now));
        last = now;
        const age = now - born;
        // The whole text is laid out from the start, unwritten letters invisible, so a word that won't fit goes to the next line at once.
        const moving = age > GROW - SWEEP || o.calm;
        if (moving && n < 0) n = Math.min(0, n + dt / SWEEP * LEAD);
        else if (moving && n < target.length) n = Math.min(target.length, n + dt / 1000 * (RATE + Math.max(0, target.length - n - 80) * 2));
        const i = Math.max(0, Math.floor(n));
        const shown = target.slice(0, i), unshown = target.slice(i);
        if (txt.textContent !== shown) txt.textContent = shown;
        if (rest.textContent !== unshown) rest.textContent = unshown;
        const fr = flow.getBoundingClientRect();
        // Lines written so far and how far right they reach.
        const lines = [...txt.getClientRects()].filter(r => r.width > 0);
        const reach = lines.reduce((m, r) => Math.max(m, r.right - fr.left), 0);
        const rows = lines.length ? Math.round((lines[lines.length - 1].bottom - lines[0].top) / LH) : 1;
        // The dot slides across the next letter's place, and that letter appears once the dot has passed it.
        const next = at(i, fr);
        let x = lastX, y = lastY;
        if (next) {
          x = next.x + Math.max(0, n - i) * next.w;
          y = next.y;
        } else if (lines.length) {
          const l = lines[lines.length - 1];
          x = l.right - fr.left;
          y = l.top - fr.top + l.height / 2;
        }
        lastX = x;
        lastY = y;
        const ended = final && n >= target.length;
        if (ended && !doneAt) doneAt = now;
        // Size of the round shape while it fades in: a small circle that grows, then stretches into the card.
        const a = Math.min(1, age / IN), g = ease((age - IN) / (GROW - IN));
        const round = o.calm ? H : age < IN ? lerp(.3, .42, a) * H : age < GROW - SWEEP ? lerp(.42, .66, g) * H : H;
        const tailOut = doneAt ? (o.calm ? 1 : ease((now - doneAt - END_WAIT) / END)) : 0;
        const start = H / 2, sweep = moving && n < 0 ? ease(1 + n / LEAD) : 1;
        const cx = !moving ? start : lerp(start, PX + x + AFTER + D / 2, n < 0 ? sweep : 1);
        const cy = !moving ? start : PY + y;
        const k = o.calm ? 1 : 1 - Math.exp(-dt / 40);
        if (moving) {
          const wantW = tailOut > 0 ? Math.max(H, PX + reach + PX) : Math.max(H, PX + reach + PX, cx + D / 2 + PAD_DOT);
          w = wantW > w ? wantW : lerp(w, wantW, k);
          // A new line makes the card taller at once, as Skydive's does; it never clips the line being written.
          const wantH = PY * 2 + Math.max(1, rows, Math.round((y + LH / 2) / LH)) * LH;
          h = wantH > h ? wantH : lerp(h, wantH, k);
        } else w = h = round;
        // The round left end keeps its center while the circle grows into the card's full height.
        const off = (H - Math.min(h, H)) / 2;
        body.style.width = w + "px";
        body.style.height = h + "px";
        body.style.transform = `translate(${off}px,${off}px)`;
        body.style.borderRadius = Math.min(h, H) / 2 + "px";
        el.style.opacity = o.calm ? 1 : a.toFixed(3);
        el.style.filter = !o.calm && age < IN ? `blur(${(5 * (1 - a)).toFixed(2)}px)` : "";
        // The dot: a speck that grows inside the circle, leads the writing, and at the end slips out as a round tail.
        const grow = o.calm ? 1 : age < GROW ? lerp(.07, .82, ease(age / GROW)) : Math.min(1, .82 + (age - GROW) / 400);
        const tailX = w + GAP + D / 2;
        const dx = tailOut > 0 ? lerp(cx, tailX, tailOut) : cx;
        const size = grow * (1 - tailOut);
        dot.style.width = dot.style.height = D + "px";
        dot.style.transform = `translate(${dx - D / 2}px,${cy - D / 2}px) scale(${size.toFixed(3)})`;
        tail.style.width = tail.style.height = D + "px";
        tail.style.opacity = tailOut > 0 ? 1 : 0;
        tail.style.transform = `translate(${dx - D / 2}px,${cy - D / 2}px) scale(${lerp(.55, 1, tailOut).toFixed(3)})`;
        el.style.width = w + GAP + D + "px";
        el.style.height = h + "px";
        if (wipeAt) {
          const q = Math.min(1, Math.max(0, (now - wipeAt) / WIPE)), p = q * q * (3 - 2 * q);
          el.style.clipPath = `inset(-30px -60px -30px ${(-30 + p * (w + GAP + D + 60)).toFixed(1)}px)`;
          if (p >= 1) { gone = true; el.remove() }
        }
      },
    };
    return card;
  };
})();

