function diveSeen(e){
  if(e.closest("[aria-hidden=true],[inert]"))return false;
  const r=e.getBoundingClientRect();if(r.width<2||r.height<2)return false;
  const s=getComputedStyle(e);return s.visibility!=="hidden"&&s.display!=="none"&&+s.opacity>.05;
}
function diveName(e){
  const by=(e.getAttribute("aria-labelledby")||"").split(/\s+/).map(i=>i&&document.getElementById(i)?.textContent).filter(Boolean).join(" ");
  const own=e.matches("input,textarea,select")?[...(e.labels||[])].map(l=>e.tagName==="SELECT"?l.textContent.replace(e.textContent,""):l.textContent).join(" ")||e.placeholder||(/^(submit|button|reset)$/.test(e.type)?e.value||"Submit":""):e.innerText;
  const t=e.getAttribute("aria-label")||by||own||e.title||e.querySelector("img[alt],svg[aria-label]")?.getAttribute("alt")||e.querySelector("svg title")?.textContent||e.name||"";
  return String(t).replace(/\s+/g," ").trim().slice(0,90);
}
// What belongs to the user alone: Dive never types into these.
function diveSecret(e){return e.type==="password"||/password|one-time|cc-|iban/i.test(e.autocomplete||"")||/passw|card.?(number|nr)|cvv|cvc|creditcard|iban/i.test((e.name||"")+" "+(e.id||""))}
function diveValue(e){return diveSecret(e)?"":e.tagName==="SELECT"?e.selectedOptions[0]?.text||"":/^(checkbox|radio)$/.test(e.type)?(e.checked?"on":"off"):String(e.value||"").slice(0,60)}
function diveKind(e){
  if(e.isContentEditable||e.tagName==="TEXTAREA")return"field";
  if(e.tagName==="SELECT")return"menu";
  if(e.tagName==="INPUT")return/^(submit|button|reset|image)$/.test(e.type)?"button":/^(checkbox|radio)$/.test(e.type)?e.type:"field";
  return e.getAttribute("role")||(e.tagName==="A"?"link":"button");
}
function diveText(most){
  const root=document.body;if(!root)return"";
  let t=(document.querySelector("article")?.innerText.length>600?document.querySelector("article"):root).innerText;
  if(location.host==="duckduckgo.com"){const i=t.indexOf("Any time\n");if(i>0)t=t.slice(i+9)}
  // Tables and forecasts come out one word to a line; those go together again.
  const out=[];let short=false;
  for(const l of t.replace(/[ \t\u00a0]+/g," ").split("\n").map(l=>l.trim()).filter(Boolean)){
    if(short&&l.length<=24&&out.at(-1).length<160)out[out.length-1]+=" | "+l;else out.push(l);
    short=l.length<=24;
  }
  return out.join("\n").slice(0,most);
}
function diveAll(){return[...document.querySelectorAll("a[href],button,input:not([type=hidden]),textarea,select,summary,[role=button],[role=link],[role=tab],[role=menuitem],[role=option],[role=checkbox],[role=combobox],[role=textbox],[contenteditable=true]")].filter(diveSeen)}
function diveInView(e){const r=e.getBoundingClientRect();return r.bottom>0&&r.top<innerHeight}
function diveRead(most,count){
  const all=diveAll();
  const list=[...all.filter(diveInView),...all.filter(e=>!diveInView(e))].filter(e=>diveName(e)).slice(0,count);
  window.diveList=list;
  return{title:document.title,url:location.href,text:diveText(most),items:list.map((e,n)=>({n,kind:diveSecret(e)?"private field":diveKind(e),name:diveName(e),value:diveValue(e)}))};
}
function diveAt(n){
  const e=(window.diveList||[])[n];
  if(!e||!e.isConnected)return{no:"That is no longer on the page. Read it again first."};
  e.scrollIntoView({block:"center",behavior:"instant"});
  const f=e.form||e.closest("form"),b=f&&f.querySelector("button:not([type=button]),input[type=submit]");
  const name=diveName(e),search=e.type==="search"||e.getAttribute("role")==="searchbox"||f?.getAttribute("role")==="search"||/search|zoek|find/i.test(name+" "+(e.name||"")+" "+(f?.action||""));
  return{name,host:location.host.replace(/\./g," "),title:document.title,search,submit:b?diveName(b):""};
}
function diveClick(n){
  const e=window.diveList[n],r=e.getBoundingClientRect(),o={bubbles:true,cancelable:true,composed:true,view:window,clientX:r.x+r.width/2,clientY:r.y+r.height/2,button:0};
  for(const[C,k]of[[PointerEvent,"pointerdown"],[MouseEvent,"mousedown"],[PointerEvent,"pointerup"],[MouseEvent,"mouseup"]])e.dispatchEvent(new C(k,o));
  e.focus?.();e.click();
}
function diveType(n,text){
  const e=window.diveList[n];
  if(diveSecret(e))return{no:"That field is private. The user fills it in themselves; tell them in a few words."};
  e.focus();
  if(e.tagName==="SELECT"){
    const o=[...e.options].find(o=>o.text.trim().toLowerCase()===text.trim().toLowerCase())||[...e.options].find(o=>o.text.toLowerCase().includes(text.trim().toLowerCase()));
    if(!o)return{no:"That menu only has: "+[...e.options].slice(0,30).map(o=>o.text.trim()).join(", ")};
    e.value=o.value;
  }else if(e.isContentEditable){getSelection().selectAllChildren(e);document.execCommand("insertText",false,text);return{ok:true}}
  else if(e.matches("input,textarea"))Object.getOwnPropertyDescriptor(e.tagName==="INPUT"?HTMLInputElement.prototype:HTMLTextAreaElement.prototype,"value").set.call(e,text);
  else return{no:"Nothing can be typed there."};
  e.dispatchEvent(new InputEvent("input",{bubbles:true,data:text,inputType:"insertText"}));e.dispatchEvent(new Event("change",{bubbles:true}));
  return{ok:true};
}
function diveEnter(n){
  const e=window.diveList[n],k={key:"Enter",code:"Enter",keyCode:13,which:13,bubbles:true,cancelable:true,composed:true};
  const go=e.dispatchEvent(new KeyboardEvent("keydown",k));e.dispatchEvent(new KeyboardEvent("keypress",k));e.dispatchEvent(new KeyboardEvent("keyup",k));
  if(go&&e.tagName!=="TEXTAREA"&&!e.isContentEditable&&e.form)e.form.requestSubmit?e.form.requestSubmit():e.form.submit();
}
