// What other apps say about their buttons, fields and windows, through Windows' UI Automation, and the look of the whole screen.
use crate::engine::lock;
use crate::gate::Focus;
use crate::quick::{Thing, What};
use crate::{mac, os};
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{E_ACCESSDENIED, E_INVALIDARG, E_NOINTERFACE, E_NOTIMPL, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Accessibility::{
    AutomationElementMode_Full, CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationCacheRequest, IUIAutomationElement, IUIAutomationInvokePattern, IUIAutomationScrollPattern,
    IUIAutomationSelectionItemPattern, IUIAutomationTextPattern, IUIAutomationTogglePattern, IUIAutomationValuePattern, TreeScope, TreeScope_Children, TreeScope_Element, TreeScope_Subtree, UIA_AriaPropertiesPropertyId, UIA_AriaRolePropertyId,
    UIA_AutomationIdPropertyId, UIA_BoundingRectanglePropertyId, UIA_CONTROLTYPE_ID, UIA_ControlTypePropertyId, UIA_FrameworkIdPropertyId, UIA_FullDescriptionPropertyId, UIA_HelpTextPropertyId,
    UIA_InvokePatternId, UIA_IsExpandCollapsePatternAvailablePropertyId, UIA_IsOffscreenPropertyId, UIA_IsPasswordPropertyId, UIA_IsScrollPatternAvailablePropertyId, UIA_IsTextPatternAvailablePropertyId,
    UIA_IsValuePatternAvailablePropertyId, UIA_NamePropertyId, UIA_PATTERN_ID, UIA_PROPERTY_ID, UIA_ProcessIdPropertyId, UIA_ScrollPatternId, UIA_SelectionItemPatternId, UIA_TextPatternId, UIA_ToggleToggleStatePropertyId,
    UIA_TogglePatternId, UIA_ValueIsReadOnlyPropertyId, UIA_ValuePatternId,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::Magnification::{MAGCOLOREFFECT, MagInitialize, MagSetFullscreenColorEffect};
use windows::Win32::UI::WindowsAndMessaging::{
    DM_GETDEFID, GA_ROOT, GetAncestor, GetDlgItem, GetForegroundWindow, GetMenu, GetMenuItemCount, GetMenuItemInfoW, GetMenuItemRect, GetWindowRect, HMENU, IsIconic, IsWindowVisible, MENUITEMINFOW, MFS_DISABLED,
    MIIM_STATE, MIIM_STRING, MIIM_SUBMENU, PostMessageW, SHOW_WINDOW_CMD, SMTO_ABORTIFHUNG, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SWP_NOACTIVATE, SWP_NOZORDER, SendMessageTimeoutW, SetWindowPos, ShowWindow, WM_CLOSE, WindowFromPoint,
};
use windows::core::Interface;

pub mod edit;

// What Windows says when an app does not answer in time.
const NO_ANSWER: [u32; 3] = [0x8013_1505, 0x8001_0100, 0x8001_010A];
// What it says when an action was certainly not done: not enabled, no longer there, not something it can do, wrong question, not allowed.
const UNABLE: [u32; 8] = [0x8004_0200, 0x8004_0201, 0x8004_0204, 0x8013_1509, E_NOINTERFACE.0 as u32, E_NOTIMPL.0 as u32, E_INVALIDARG.0 as u32, E_ACCESSDENIED.0 as u32];

thread_local! {
    // One question an app leaves unanswered is enough: the next ones would each take as long.
    static HANGS: Cell<bool> = const { Cell::new(false) };
}

struct Auto(IUIAutomation);

// Windows lets any thread use it.
unsafe impl Send for Auto {}
unsafe impl Sync for Auto {}

fn auto() -> Option<&'static IUIAutomation> {
    static ALL: OnceLock<Option<Auto>> = OnceLock::new();
    ALL.get_or_init(|| {
        os::ready();
        let a: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) }.ok()?;
        // An app that hangs must not hang Dive.
        if let Ok(b) = a.cast::<IUIAutomation2>() {
            unsafe {
                let _ = b.SetConnectionTimeout(400);
                let _ = b.SetTransactionTimeout(400);
            }
        }
        Some(Auto(a))
    })
    .as_ref()
    .map(|a| &a.0)
}

struct Asked(IUIAutomationCacheRequest);

unsafe impl Send for Asked {}
unsafe impl Sync for Asked {}

const WHAT: [UIA_PROPERTY_ID; 18] = [
    UIA_ControlTypePropertyId, UIA_NamePropertyId, UIA_BoundingRectanglePropertyId, UIA_HelpTextPropertyId, UIA_FullDescriptionPropertyId, UIA_IsPasswordPropertyId, UIA_IsOffscreenPropertyId, UIA_AriaRolePropertyId, UIA_AriaPropertiesPropertyId,
    UIA_AutomationIdPropertyId, UIA_FrameworkIdPropertyId, UIA_ProcessIdPropertyId, UIA_IsTextPatternAvailablePropertyId, UIA_IsValuePatternAvailablePropertyId, UIA_IsExpandCollapsePatternAvailablePropertyId,
    UIA_IsScrollPatternAvailablePropertyId, UIA_ValueIsReadOnlyPropertyId, UIA_ToggleToggleStatePropertyId,
];

// Several answers for the price of one question, of a thing alone or with all that is in it.
fn request(scope: TreeScope) -> Option<&'static IUIAutomationCacheRequest> {
    static ONE: OnceLock<Option<Asked>> = OnceLock::new();
    static ALL: OnceLock<Option<Asked>> = OnceLock::new();
    let kept = if scope == TreeScope_Subtree { &ALL } else { &ONE };
    kept.get_or_init(|| unsafe {
        let r = auto()?.CreateCacheRequest().ok()?;
        WHAT.iter().for_each(|p| drop(r.AddProperty(*p)));
        r.SetTreeScope(scope).ok()?;
        r.SetAutomationElementMode(AutomationElementMode_Full).ok()?;
        Some(Asked(r))
    })
    .as_ref()
    .map(|a| &a.0)
}

// An app's own handle on something, and the window it was read from.
#[derive(Debug)]
pub struct El {
    e: IUIAutomationElement,
    win: u32,
}

unsafe impl Send for El {}
unsafe impl Sync for El {}

fn heard<T>(r: windows::core::Result<T>) -> Option<T> {
    match r {
        Ok(v) => Some(v),
        Err(e) => {
            if NO_ANSWER.contains(&(e.code().0 as u32)) {
                HANGS.set(true);
            }
            None
        }
    }
}

// All that was asked about something at once. The kinds go by the names the rest of Dive knows them by.
#[derive(Clone, Default)]
struct Info {
    role: &'static str,
    sub: &'static str,
    name: String,
    help: String,
    at: Option<[f64; 4]>,
    away: bool,
    id: String,
    scrolls: bool,
    toggled: i32,
}

fn yes(e: &IUIAutomationElement, p: UIA_PROPERTY_ID) -> bool {
    unsafe { e.GetCachedPropertyValue(p) }.ok().and_then(|v| bool::try_from(&v).ok()).unwrap_or(false)
}

fn whole(e: &IUIAutomationElement, p: UIA_PROPERTY_ID) -> Option<i32> {
    unsafe { e.GetCachedPropertyValue(p) }.ok().and_then(|v| i32::try_from(&v).ok())
}

fn words_of(e: &IUIAutomationElement, p: UIA_PROPERTY_ID) -> String {
    unsafe { e.GetCachedPropertyValue(p) }.ok().and_then(|v: VARIANT| windows::core::BSTR::try_from(&v).ok()).map(|t| t.to_string()).unwrap_or_default()
}

// In old menus the shortcut comes along behind the name.
fn clean(t: &str) -> String {
    t.split('\t').next().unwrap_or("").trim().to_string()
}

const BUTTON: i32 = 50000;
const EDIT: i32 = 50004;
const DOCUMENT: i32 = 50030;

fn role(e: &IUIAutomationElement, kind: i32, web: bool, aria: &str, id: &str, name: &str) -> (&'static str, &'static str) {
    let opens = || yes(e, UIA_IsExpandCollapsePatternAvailablePropertyId);
    let low = |t: &str| t.to_lowercase();
    match kind {
        BUTTON => (if opens() { "AXMenuButton" } else { "AXButton" }, ""),
        50001 => ("AXGroup", ""),
        50002 => ("AXCheckBox", ""),
        50003 => {
            let writes = yes(e, UIA_IsTextPatternAvailablePropertyId) || !web && yes(e, UIA_IsValuePatternAvailablePropertyId) && !yes(e, UIA_ValueIsReadOnlyPropertyId);
            (if writes { "AXComboBox" } else { "AXPopUpButton" }, if writes && aria == "searchbox" { "AXSearchField" } else { "" })
        }
        EDIT => {
            let seeks = aria == "searchbox" || ["searchbox", "search box", "searchtext", "searchedit"].iter().any(|s| low(id).contains(s)) || low(name).starts_with("search");
            let sub = if yes(e, UIA_IsPasswordPropertyId) { "AXSecureTextField" } else if seeks { "AXSearchField" } else { "" };
            (if words_of(e, UIA_AriaPropertiesPropertyId).contains("multiline=true") { "AXTextArea" } else { "AXTextField" }, sub)
        }
        50005 => ("AXLink", ""),
        50006 => ("AXImage", ""),
        50007 | 50024 | 50029 => ("AXRow", ""),
        50008 => ("AXList", ""),
        50009 => ("AXMenu", ""),
        50010 => ("AXMenuBar", ""),
        50011 => ("AXMenuItem", ""),
        50012 => ("AXProgressIndicator", ""),
        50013 => ("AXRadioButton", ""),
        50014 => ("AXScrollBar", ""),
        50015 => ("AXSlider", ""),
        50016 => ("AXIncrementor", ""),
        50017 => ("AXGroup", ""),
        50018 => ("AXTabGroup", ""),
        50019 => ("AXRadioButton", "AXTabButton"),
        50020 => ("AXStaticText", ""),
        50021 => ("AXToolbar", ""),
        50022 => ("AXHelpTag", ""),
        50023 => ("AXOutline", ""),
        50028 | 50036 => ("AXTable", ""),
        50031 => ("AXMenuButton", ""),
        50035 => ("AXButton", ""),
        DOCUMENT if web => ("AXWebArea", ""),
        DOCUMENT => ("AXTextArea", ""),
        50032 => ("AXWindow", ""),
        50037 => ("AXTitleBar", ""),
        50033 if yes(e, UIA_IsScrollPatternAvailablePropertyId) => ("AXScrollArea", ""),
        _ => ("AXGroup", ""),
    }
}

fn info(e: &IUIAutomationElement) -> Info {
    unsafe {
        let web = e.CachedFrameworkId().is_ok_and(|f| ["Chrome", "Gecko", "InternetExplorer"].iter().any(|w| f == *w));
        let kind = e.CachedControlType().map_or(0, |k: UIA_CONTROLTYPE_ID| k.0);
        let name = clean(&e.CachedName().map(|t| t.to_string()).unwrap_or_default());
        let (id, aria) = (e.CachedAutomationId().map(|t| t.to_string()).unwrap_or_default(), e.CachedAriaRole().map(|t| t.to_string()).unwrap_or_default());
        let (role, sub) = role(e, kind, web, &aria, &id, &name);
        let help = Some(words_of(e, UIA_FullDescriptionPropertyId)).filter(|t| !t.is_empty()).unwrap_or_else(|| e.CachedHelpText().map(|t| t.to_string()).unwrap_or_default());
        let at = e.CachedBoundingRectangle().ok().filter(|r| r.right > r.left && r.bottom > r.top).map(os::points);
        Info {
            role,
            sub,
            name,
            help: clean(&help),
            at,
            away: e.CachedIsOffscreen().is_ok_and(|o| o.as_bool()),
            id,
            scrolls: yes(e, UIA_IsScrollPatternAvailablePropertyId),
            toggled: whole(e, UIA_ToggleToggleStatePropertyId).unwrap_or(2),
        }
    }
}

const FIELDS: [&str; 3] = ["AXTextField", "AXTextArea", "AXComboBox"];

impl Info {
    fn field(&self) -> bool {
        FIELDS.contains(&self.role)
    }

    // Everything it goes by.
    fn names(&self) -> Vec<String> {
        let seeks = if self.field() && self.sub == "AXSearchField" { "Search" } else { "" };
        [self.name.as_str(), self.help.as_str(), seeks].iter().filter(|t| !t.is_empty()).map(|t| t.to_string()).collect()
    }

    // The same for a list: what explains it only when it has no name.
    fn called(&self) -> Vec<String> {
        let mut names = vec![self.name.clone()];
        if self.field() {
            names.push(self.help.clone());
            names.push(if self.sub == "AXSearchField" { "Search".into() } else { String::new() });
        }
        names.retain(|t| !t.is_empty());
        if names.is_empty() && kind(self.role, self.sub).is_some_and(|k| k != What::Row) && !self.help.is_empty() {
            names.push(self.help.clone());
        }
        names
    }
}

impl El {
    fn new(e: IUIAutomationElement, win: u32) -> Self {
        Self { e, win }
    }

    fn info(&self) -> Info {
        info(&self.e)
    }

    // The same as it is now.
    fn anew(&self) -> Option<El> {
        heard(unsafe { self.e.BuildUpdatedCache(request(TreeScope_Element)?) }).map(|e| El::new(e, self.win))
    }

    fn up(&self) -> Option<El> {
        let e = unsafe { heard(auto()?.ControlViewWalker())?.GetParentElementBuildCache(&self.e, request(TreeScope_Element)?) };
        heard(e).map(|e| El::new(e, self.win))
    }

    // What came along with it when all that is in it was asked for.
    fn kept(&self) -> Vec<El> {
        unsafe {
            let Ok(all) = self.e.GetCachedChildren() else { return Vec::new() };
            (0..all.Length().unwrap_or(0)).filter_map(|i| all.GetElement(i).ok()).map(|e| El::new(e, self.win)).collect()
        }
    }

    fn inside(&self) -> Vec<El> {
        if HANGS.get() {
            return Vec::new();
        }
        let all = || unsafe {
            let a = auto()?;
            heard(self.e.FindAllBuildCache(TreeScope_Children, &heard(a.ControlViewCondition())?, request(TreeScope_Element)?))
        };
        let Some(all) = all() else { return Vec::new() };
        unsafe { (0..all.Length().unwrap_or(0)).filter_map(|i| all.GetElement(i).ok()).map(|e| El::new(e, self.win)).collect() }
    }

    fn can<T: Interface>(&self, what: UIA_PATTERN_ID) -> Option<T> {
        if HANGS.get() { None } else { heard(unsafe { self.e.GetCurrentPatternAs::<T>(what) }) }
    }

    fn is(&self, other: &El) -> bool {
        auto().is_some_and(|a| unsafe { a.CompareElements(&self.e, &other.e) }.is_ok_and(|s| s.as_bool()))
    }

    // What is written in it, no further than this many characters.
    fn text(&self, most: i32) -> Option<String> {
        if let Some(t) = self.can::<IUIAutomationTextPattern>(UIA_TextPatternId) {
            return heard(unsafe { t.DocumentRange() }).and_then(|r| heard(unsafe { r.GetText(most) })).map(|t| t.to_string());
        }
        self.can::<IUIAutomationValuePattern>(UIA_ValuePatternId).and_then(|v| heard(unsafe { v.CurrentValue() })).map(|t| t.to_string())
    }
}

fn shared(a: [f64; 4], b: [f64; 4]) -> Option<[f64; 4]> {
    let (l, t) = (a[0].max(b[0]), a[1].max(b[1]));
    let (r, u) = ((a[0] + a[2]).min(b[0] + b[2]), (a[1] + a[3]).min(b[1] + b[3]));
    (r - l > 2.0 && u - t > 2.0).then_some([l, t, r - l, u - t])
}

// What a field holds, or whether something is on. Of a password only its place is known.
fn value(i: &Info, e: &El) -> String {
    const LONG: i32 = 500;
    match i.role {
        _ if i.sub == "AXSecureTextField" => "private, only the user fills it in".into(),
        "AXCheckBox" => ["off", "on", ""][i.toggled.clamp(0, 2) as usize].into(),
        r if FIELDS.contains(&r) => e.text(LONG).filter(|t| t.chars().count() < LONG as usize).map(|t| t.trim().to_string()).unwrap_or_default(),
        _ => String::new(),
    }
}

fn kind(role: &str, sub: &str) -> Option<What> {
    Some(match role {
        "AXMenuBarItem" => What::Menu,
        "AXButton" | "AXMenuButton" | "AXPopUpButton" | "AXMenuItem" => What::Button,
        "AXRadioButton" if sub == "AXTabButton" => What::Tab,
        "AXRadioButton" | "AXCheckBox" => What::Check,
        "AXLink" => What::Link,
        "AXTextField" | "AXTextArea" | "AXComboBox" => What::Field,
        "AXStaticText" | "AXImage" => What::Text,
        "AXRow" => What::Row,
        _ => return None,
    })
}

fn set(h: HWND, how: SHOW_WINDOW_CMD) {
    unsafe {
        let _ = ShowWindow(h, how);
    }
}

fn foreground() -> HWND {
    unsafe { GetForegroundWindow() }
}

// The window of an app that counts as in front, first the menus and lists that hang open over it.
fn roots(pid: i32) -> Vec<HWND> {
    let front = foreground();
    let main = if os::owner(front) as i32 == pid { Some(front) } else { os::tops().into_iter().find(|h| os::proper(*h) && os::seen(*h) && os::owner(*h) as i32 == pid) };
    let Some(main) = main else { return Vec::new() };
    let above = os::shown().into_iter().take_while(|t| t.hwnd != main).filter(|t| t.pid as i32 == pid && os::pops(t.hwnd)).map(|t| t.hwnd);
    above.chain([main]).collect()
}

fn from_window(h: HWND) -> Option<El> {
    HANGS.set(false);
    heard(unsafe { auto()?.ElementFromHandleBuildCache(h, request(TreeScope_Element)?) }).map(|e| El::new(e, os::number(h)))
}

// Where something from an earlier reading is now. None unless the app still has that very thing, under the same name, in the window in front.
pub fn again(t: &Thing) -> Option<[f64; 4]> {
    HANGS.set(false);
    let e = t.el.as_ref()?;
    let front = foreground();
    let hangs = || os::pops(os::hwnd(e.win)) && unsafe { IsWindowVisible(os::hwnd(e.win)) }.as_bool() && os::owner(os::hwnd(e.win)) == os::owner(front);
    if e.win != os::number(front) && !hangs() {
        return None;
    }
    placed_now(t)
}

fn placed_now(t: &Thing) -> Option<[f64; 4]> {
    let i = t.el.as_ref()?.anew()?.info();
    let own = i.called();
    // The words in a row are among its names, after its own.
    let same = if t.what == What::Row { !own.is_empty() && t.names.starts_with(&own) } else { own == t.names };
    i.at.filter(|_| kind_in(&i) == Some(t.what) && same)
}

fn kind_in(i: &Info) -> Option<What> {
    kind(i.role, i.sub)
}

// The same, also while another app is in front.
pub fn place(t: &Thing) -> Option<[f64; 4]> {
    HANGS.set(false);
    placed_now(t)
}

// The pages in the front window of a browser, by the address and the title the browser has for them, and where that window is. Not the address bar, where anything can be typed. There can be more than one: panels, and two tabs side by side.
pub type Pages = (Vec<(String, String)>, [f64; 4]);

pub fn pages(pid: i32) -> Option<Pages> {
    let main = *roots(pid).last()?;
    Some((pages_in(main)?, os::points(os::frame(main))))
}

pub fn pages_in(main: HWND) -> Option<Vec<(String, String)>> {
    let (start, mut found) = (Instant::now(), Vec::new());
    let mut todo = VecDeque::from([from_window(main)?]);
    while let Some(e) = todo.pop_front() {
        if start.elapsed() > Duration::from_millis(400) || HANGS.get() {
            return None;
        }
        let i = e.info();
        if i.role == "AXWebArea" {
            let url = e.can::<IUIAutomationValuePattern>(UIA_ValuePatternId).and_then(|v| heard(unsafe { v.CurrentValue() })).map(|t| t.to_string()).unwrap_or_default();
            // Browsers draw their own bars as pages too.
            if !["chrome://", "edge://", "devtools://"].iter().any(|own| url.starts_with(own) && i.at.is_none_or(|a| a[3] < 120.0)) {
                found.push((url, i.name));
            }
        } else if !["AXToolbar", "AXTabGroup"].contains(&i.role) && kind_in(&i).is_none_or(|k| k == What::Row) {
            todo.extend(e.inside());
        }
    }
    Some(found)
}

// The tabs of a browser window from left to right: what each is called, whether it is in front, and the browser's own handle on it.
pub fn tabs(h: HWND) -> Vec<(String, bool, El)> {
    let (start, mut found) = (Instant::now(), Vec::new());
    let mut todo = VecDeque::from_iter(from_window(h));
    while let Some(e) = todo.pop_front() {
        if start.elapsed() > Duration::from_secs(2) || HANGS.get() {
            break;
        }
        let i = e.info();
        if i.sub == "AXTabButton" {
            let front = e.can::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId).and_then(|s| heard(unsafe { s.CurrentIsSelected() })).is_some_and(|s| s.as_bool());
            found.push((i.name, front, e));
        } else if i.role != "AXWebArea" {
            todo.extend(e.inside());
        }
    }
    found
}

pub fn choose_tab(e: &El) -> bool {
    HANGS.set(false);
    e.can::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId).is_some_and(|s| heard(unsafe { s.Select() }).is_some())
}

// By its own cross, which only some show.
pub fn close_tab(e: &El) -> bool {
    HANGS.set(false);
    e.inside().iter().filter(|b| b.info().role == "AXButton").find_map(|b| b.can::<IUIAutomationInvokePattern>(UIA_InvokePatternId)).is_some_and(|i| heard(unsafe { i.Invoke() }).is_some())
}

// The file window an app has open for the user to pick from, with the field for names and the button that opens them.
pub fn picking() -> Option<(HWND, HWND, HWND)> {
    let h = foreground();
    picker()?;
    let (names, open) = unsafe { (GetDlgItem(Some(h), 1148).ok()?, GetDlgItem(Some(h), 1).ok()?) };
    let field = os::children(names).into_iter().find(|c| os::class(*c).eq_ignore_ascii_case("edit")).unwrap_or(names);
    Some((h, field, open))
}

// Asks for a window with all that is in it, on a thread of its own as that cannot be broken off.
fn all_of(h: HWND, most: Duration) -> Option<El> {
    let (tx, rx) = channel::<Option<El>>();
    let n = os::number(h);
    std::thread::spawn(move || {
        let got = (|| heard(unsafe { auto()?.ElementFromHandleBuildCache(os::hwnd(n), request(TreeScope_Subtree)?) }).map(|e| El::new(e, n)))();
        let _ = tx.send(got);
    });
    rx.recv_timeout(most).ok().flatten()
}

// Apps in which everything at once took too long.
static LARGE: Mutex<Option<HashMap<i32, Instant>>> = Mutex::new(None);

fn browses(h: HWND) -> bool {
    let c = os::class(h);
    c.starts_with("Chrome_WidgetWin") || c.starts_with("Mozilla")
}

// Everything with a name that shows in the window in front, and whether that is really all of it.
pub fn things(pid: i32, most: Duration) -> (Vec<Thing>, bool) {
    let (start, mut found) = (Instant::now(), Vec::new());
    HANGS.set(false);
    let all = roots(pid);
    if all.is_empty() || auto().is_none() {
        return (found, false);
    }
    let everywhere = [f64::MIN / 4.0, f64::MIN / 4.0, f64::MAX / 2.0, f64::MAX / 2.0];
    let large = lock(&LARGE).get_or_insert_default().get(&pid).is_some_and(|t| t.elapsed() < Duration::from_secs(120));
    let mut whole = true;
    for h in all {
        let left = most.saturating_sub(start.elapsed());
        let at_once = !large && !browses(h);
        let top = if at_once { all_of(h, left * 2 / 3) } else { from_window(h) };
        let (top, at_once) = match top {
            Some(t) => (t, at_once),
            None if at_once => {
                lock(&LARGE).get_or_insert_default().insert(pid, Instant::now());
                let Some(t) = from_window(h) else { whole = false; continue };
                (t, false)
            }
            None => {
                whole = false;
                continue;
            }
        };
        whole &= read(top, at_once, &mut found, everywhere, &|| start.elapsed() > most);
    }
    (found, whole && !HANGS.get())
}

fn read(top: El, at_once: bool, found: &mut Vec<Thing>, everywhere: [f64; 4], late: &dyn Fn() -> bool) -> bool {
    // With each: the part of the screen it can show in, and whether it is in a menu bar or a row.
    let mut todo: VecDeque<(El, [f64; 4], &'static str)> = VecDeque::from([(top, everywhere, "")]);
    while let Some((e, clip, of)) = todo.pop_front() {
        if late() || HANGS.get() {
            return false;
        }
        let mut i = e.info();
        if i.role == "AXMenuItem" && of == "AXMenuBar" {
            i.role = "AXMenuBarItem";
        }
        let seen = match i.at {
            Some(a) => match shared(a, clip) {
                Some(seen) => Some(seen),
                None => continue,
            },
            None => None,
        };
        // Its columns are fields that can be renamed.
        if i.role == "AXTextField" && i.id.starts_with("System.") {
            continue;
        }
        let (what, names) = (kind_in(&i), i.called());
        let named = !names.is_empty();
        let into = if at_once { e.kept() } else if matches!(what, Some(What::Menu | What::Text | What::Field)) || what.is_some_and(|k| k != What::Row) && named || i.away && seen.is_none() { Vec::new() } else { e.inside() };
        // What repeats the row it is in says nothing new.
        let again = i.role == "AXStaticText" && of == "AXRow" && found.iter().rev().take(6).any(|t| t.what == What::Row && t.names == names);
        if let (Some(what), Some(at), true, false) = (what, seen, named && !i.away, again) {
            let value = value(&i, &e);
            found.push(Thing { names, what, at, path: Vec::new(), value, el: Some(Arc::new(e)) });
        }
        // What is in a closed menu, or only repeats the name of its button, does not matter.
        if matches!(what, Some(What::Menu | What::Text | What::Field)) || what.is_some_and(|k| k != What::Row) && named {
            continue;
        }
        let inner = if i.scrolls || ["AXWebArea", "AXWindow", "AXOutline", "AXTable", "AXList"].contains(&i.role) { seen.unwrap_or(clip) } else { clip };
        let of = if ["AXMenuBar", "AXRow"].contains(&i.role) { i.role } else { "" };
        todo.extend(into.into_iter().map(|c| (c, inner, of)));
    }
    true
}

// What is in the menus of the app in front, all closed; each is where its menu begins. Only windows with menus of the old kind tell that.
pub fn menus(pid: i32, _most: Duration) -> (Vec<Thing>, bool) {
    let mut found = Vec::new();
    let Some(h) = roots(pid).pop() else { return (found, false) };
    unsafe {
        let bar = GetMenu(h);
        for i in 0..if bar.is_invalid() { 0 } else { GetMenuItemCount(Some(bar)).max(0) as u32 } {
            let mut at = Default::default();
            let Some((title, _, Some(inside))) = item(bar, i) else { continue };
            if GetMenuItemRect(Some(h), bar, i, &mut at).is_ok() {
                list(inside, vec![title], os::points(at), &mut found);
            }
        }
    }
    (found, true)
}

// Deeper than a menu in a menu are lists like fonts and recent files.
fn list(m: HMENU, path: Vec<String>, at: [f64; 4], found: &mut Vec<Thing>) {
    for i in 0..unsafe { GetMenuItemCount(Some(m)) }.max(0) as u32 {
        let Some((title, on, inside)) = item(m, i) else { continue };
        if title.is_empty() || !on {
            continue;
        }
        let path: Vec<String> = path.iter().cloned().chain([title.clone()]).collect();
        if let Some(m) = inside.filter(|_| path.len() < 3) {
            list(m, path.clone(), at, found);
        }
        found.push(Thing { names: vec![title], what: What::Button, at, path, value: String::new(), el: None });
    }
}

fn item(m: HMENU, i: u32) -> Option<(String, bool, Option<HMENU>)> {
    let mut text = [0u16; 256];
    let mut what = MENUITEMINFOW { cbSize: size_of::<MENUITEMINFOW>() as u32, fMask: MIIM_STRING | MIIM_SUBMENU | MIIM_STATE, dwTypeData: windows::core::PWSTR(text.as_mut_ptr()), cch: 255, ..Default::default() };
    unsafe { GetMenuItemInfoW(m, i, true, &mut what) }.ok()?;
    let title = clean(&os::text(&text)).replace("&&", "\u{1}").replace('&', "").replace('\u{1}', "&");
    Some((title.trim_end_matches("...").trim_end_matches('…').to_string(), what.fState.0 & MFS_DISABLED.0 == 0, (!what.hSubMenu.is_invalid()).then_some(what.hSubMenu)))
}

fn hit(at: (f64, f64)) -> Option<El> {
    HANGS.set(false);
    let p = os::pixels(at);
    let e = heard(unsafe { auto()?.ElementFromPointBuildCache(p, request(TreeScope_Element)?) })?;
    Some(El::new(e, under(at)))
}

// The window a click at a point would go to.
fn under(at: (f64, f64)) -> u32 {
    let p: POINT = os::pixels(at);
    unsafe { os::number(GetAncestor(WindowFromPoint(p), GA_ROOT)) }
}

const PRESSED: [&str; 5] = ["AXButton", "AXMenuItem", "AXMenuButton", "AXLink", "AXPopUpButton"];

// The words on what is at a point of the screen: its own, and those of the button it is part of. Also whether that is all of it: an app that hangs tells only a part or nothing.
pub fn at(x: f64, y: f64) -> (Vec<String>, bool) {
    let Some(mut e) = hit((x, y)) else { return (Vec::new(), !HANGS.get()) };
    let mut i = e.info();
    let mut found = i.names();
    let mut names = Vec::new();
    for _ in 0..4 {
        if PRESSED.contains(&i.role) {
            found.append(&mut names);
            found.extend(e.inside().iter().take(6).flat_map(|c| c.info().names()));
            break;
        }
        let Some(p) = e.up() else { break };
        e = p;
        i = e.info();
        names = i.names();
    }
    // A row or a tab is as much a thing to click as a button, and its words are often apart from it.
    if ["AXRow", "AXRadioButton", "AXCheckBox"].contains(&i.role) {
        found.append(&mut names);
    }
    found.dedup();
    (found, !HANGS.get())
}

// Presses what is at a point without the mouse. False if that did not happen and the mouse has to do it.
pub fn press(at: (f64, f64)) -> bool {
    under(at) == os::number(foreground()) && press_in(at)
}

// What was at the spot when a click was checked, and the name it was looked up by.
type Aim = ((f64, f64), String, El);
static AIM: Mutex<Option<Aim>> = Mutex::new(None);

pub fn aim(at: (f64, f64), name: &str) {
    let e = hit(at);
    *lock(&AIM) = e.map(|e| (at, name.into(), e));
}

// Whether a window or a menu came there since. Without a clear answer it did not.
fn astray((x, y): (f64, f64), now: &El) -> bool {
    let aim = lock(&AIM);
    let Some((_, name, was)) = aim.as_ref().filter(|a| (a.0.0 - x).hypot(a.0.1 - y) < 1.0) else { return false };
    if was.is(now) {
        return false;
    }
    let mut up = was.up();
    let inside = (0..5).any(|_| {
        let Some(e) = up.take() else { return false };
        let same = e.is(now);
        up = e.up();
        same
    });
    // Some apps make a new element for every question.
    let alike = || {
        let (a, b) = (was.info(), now.info());
        a.role == b.role && a.at.is_some() && a.at == b.at
    };
    !inside && !alike() && !HANGS.get() && (name.is_empty() || !self::at(x, y).0.contains(name))
}

pub fn covered(at: (f64, f64)) -> bool {
    hit(at).is_some_and(|now| astray(at, &now))
}

fn press_in(at: (f64, f64)) -> bool {
    let Some(mut e) = hit(at) else { return false };
    if astray(at, &e) {
        return false;
    }
    for _ in 0..4 {
        let i = e.info();
        // Not what opens a menu: the app may answer only once that is closed again.
        let done = match i.role {
            "AXButton" | "AXLink" => e.can::<IUIAutomationInvokePattern>(UIA_InvokePatternId).map(|p| (i.at, unsafe { p.Invoke() })),
            "AXCheckBox" => e.can::<IUIAutomationTogglePattern>(UIA_TogglePatternId).map(|p| (i.at, unsafe { p.Toggle() })),
            "AXRadioButton" => e.can::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId).map(|p| (i.at, unsafe { p.Select() })),
            _ => {
                let Some(p) = e.up() else { return false };
                e = p;
                continue;
            }
        };
        let Some((place, r)) = done else { return false };
        crate::view::pressing(place);
        return pressed(r.err().map_or(0, |e| e.code().0 as u32));
    }
    false
}

// Whether a click at a point would go to that very thing, and nothing lies over it.
pub fn reaches(t: &Thing, at: (f64, f64)) -> bool {
    let (Some(want), Some(e)) = (t.el.as_ref(), hit(at)) else { return false };
    let mut e = Some(e);
    (0..6).any(|_| {
        let Some(at) = e.take() else { return false };
        // Some apps make a new element for every question.
        let same = at.is(want) || t.what == What::Row && {
            let i = at.info();
            kind_in(&i) == Some(What::Row) && i.names().first() == t.names.first()
        };
        e = at.up();
        same
    })
}

// An app that shows a question because of the press may not answer until that is gone, so without a clear no it counts as pressed: never twice.
fn pressed(err: u32) -> bool {
    !UNABLE.contains(&err)
}

// Whether what is at a point can be scrolled. A tab or a toolbar cannot, and swallows it; an app that does not say gets the benefit of the doubt.
pub fn scrolls(at: (f64, f64)) -> bool {
    let Some(mut e) = hit(at) else { return true };
    let mut bars = false;
    for _ in 0..40 {
        let i = e.info();
        if i.role == "AXWebArea" || i.scrolls && e.can::<IUIAutomationScrollPattern>(UIA_ScrollPatternId).is_some_and(|p| unsafe { p.CurrentVerticallyScrollable() }.is_ok_and(|s| s.as_bool())) {
            return true;
        }
        bars |= ["AXToolbar", "AXMenuBar", "AXTitleBar", "AXTabGroup"].contains(&i.role) || i.sub == "AXTabButton";
        let Some(p) = e.up().filter(|_| i.role != "AXWindow") else { break };
        e = p;
    }
    !bars
}

pub fn front() -> Option<i32> {
    mac::front_app().or_else(|| mac::windows().first().map(|w| w.pid))
}

// The window where the user picks files, if the app in front has one open: whether its Open button can be pressed.
pub fn picker() -> Option<bool> {
    let h = foreground();
    if os::class(h) != "#32770" {
        return None;
    }
    // Only the one for opening has its name field in a list of earlier names under this number; the one for saving has it deeper.
    const NAME: i32 = 1148;
    const OPEN: i32 = 1;
    unsafe {
        let _name = GetDlgItem(Some(h), NAME).ok()?;
        os::children(h).iter().any(|c| os::class(*c) == "DUIViewWndClassName" || os::class(*c) == "SHELLDLL_DefView").then(|| GetDlgItem(Some(h), OPEN).is_ok_and(|b| IsWindowEnabled(b).as_bool()))
    }
}

fn focused() -> Option<El> {
    HANGS.set(false);
    let e = heard(unsafe { auto()?.GetFocusedElementBuildCache(request(TreeScope_Element)?) })?;
    Some(El::new(e, os::number(foreground())))
}

fn focused_field() -> Option<(El, Info)> {
    let e = focused()?;
    let i = e.info();
    i.field().then_some((e, i))
}

// Whether the text cursor is in a field, and whether that one is for searching.
pub fn field() -> Option<bool> {
    focused_field().map(|(_, i)| i.sub == "AXSearchField")
}

// Whether the text cursor is in a field at that place.
pub fn typing_at((x, y): (f64, f64)) -> bool {
    !crate::mcp::dry() && focused_field().and_then(|(_, i)| i.at).is_some_and(|a| x >= a[0] && y >= a[1] && x <= a[0] + a[2] && y <= a[1] + a[3])
}

pub fn typing() -> bool {
    field() == Some(false)
}

// Whether the text cursor is in a field that says it has nothing in it.
pub fn empty() -> bool {
    focused_field().is_some_and(|(e, i)| i.sub != "AXSearchField" && i.sub != "AXSecureTextField" && e.text(4).is_some_and(|t| t.trim_matches(['\r', '\n', '\u{feff}']).is_empty()))
}

fn end(t: &str, n: usize) -> String {
    t.chars().skip(t.chars().count().saturating_sub(n)).collect()
}

// Whether a field has in it what was typed, or what is there instead. None when that says nothing: an app that sends at Return empties its field, or leaves only an invisible character.
fn took(typed: &str, there: &str) -> Option<Result<(), String>> {
    let bare = |t: &str| t.chars().filter(|c| c.is_alphanumeric() || "@._-".contains(*c)).collect::<String>().to_lowercase();
    if bare(there).contains(&end(&bare(typed), 60)) {
        return Some(Ok(()));
    }
    (!typed.ends_with('\n') && !bare(there).is_empty()).then(|| Err(end(there, 120)))
}

// The same for the field with the text cursor. None also when the app does not tell, and for passwords.
pub fn holds(typed: &str) -> Option<Result<(), String>> {
    if !typed.chars().any(char::is_alphanumeric) {
        return None;
    }
    let (field, _) = focused_field().filter(|(_, i)| i.sub != "AXSecureTextField")?;
    let start = Instant::now();
    loop {
        let r = took(typed, &field.text(200_000)?);
        if r == Some(Ok(())) || r.is_none() && typed.ends_with('\n') || start.elapsed() > Duration::from_millis(300) || HANGS.get() {
            return r;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn marked(e: &El) -> Option<String> {
    let all = heard(unsafe { e.can::<IUIAutomationTextPattern>(UIA_TextPatternId)?.GetSelection() })?;
    let parts: Vec<String> = (0..unsafe { all.Length() }.unwrap_or(0)).filter_map(|i| unsafe { all.GetElement(i).ok()?.GetText(-1).ok() }).map(|t| t.to_string()).collect();
    Some(parts.join("\n").replace("\r\n", "\n").replace('\r', "\n"))
}

// What the user selected in the window in front, unless it is a password.
pub fn selected() -> Option<String> {
    const MOST: usize = 12_000;
    let t = if crate::mcp::dry() {
        std::env::var("DIVE_SELECTED").ok()?
    } else {
        let mut e = focused()?;
        if e.info().sub == "AXSecureTextField" || crate::list::front_area().is_err() {
            return None;
        }
        // On a page the selection belongs to the page, not to what is in it.
        for _ in 0..12 {
            if let Some(t) = marked(&e).filter(|t| !t.trim().is_empty()) {
                return Some(t).filter(|t| t.len() <= MOST);
            }
            if e.info().role == "AXWindow" {
                break;
            }
            e = e.up()?;
        }
        return None;
    };
    Some(t).filter(|t| !t.trim().is_empty() && t.len() <= MOST)
}

// The button that Return presses in a window that asks something.
fn by_return(h: HWND) -> String {
    if os::class(h) != "#32770" {
        return String::new();
    }
    let mut r = 0usize;
    unsafe {
        if SendMessageTimeoutW(h, DM_GETDEFID, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 100, Some(&mut r)).0 == 0 || r >> 16 & 0xffff != 0x534B {
            return String::new();
        }
        GetDlgItem(Some(h), (r & 0xffff) as i32).map(|b| os::title(b).replace('&', "")).unwrap_or_default()
    }
}

// Where the next key press goes.
pub fn focus() -> Focus {
    if crate::mcp::dry() && std::env::var_os("DIVE_FRONT").is_some() {
        return Focus { app: crate::mcp::front(), ..Default::default() };
    }
    let h = foreground();
    let mut f = Focus { app: os::name_of(os::owner(h)), window: os::title(h), default: by_return(h), ..Default::default() };
    if let Some(i) = focused().map(|e| e.info()) {
        f.role = if i.sub == "AXSearchField" { i.sub.into() } else { i.role.into() };
        f.field = i.names();
    }
    f.picks = crate::gate::sends_on_return(&f) && picker().is_some();
    f
}

// The windows of an app, by its name and maybe part of its title, or the one in front.
fn pick(app: &str, title: &str) -> Result<(i32, Option<HWND>, String), String> {
    let all = mac::owners();
    let pid = if app.is_empty() {
        front().ok_or("There is no window in front")?
    } else {
        let want = app.to_lowercase();
        let found = all.iter().find(|(_, n)| n.to_lowercase() == want).or_else(|| all.iter().find(|(_, n)| n.to_lowercase().contains(&want)));
        found.ok_or(format!("{app} has no window. Open right now: {}", all.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>().join(", ")))?.0
    };
    let who = Some(os::name_of(pid as u32)).filter(|n| !n.is_empty()).unwrap_or(app.to_string());
    let mut own = own_windows(pid).into_iter();
    let win = if title.is_empty() { own.next() } else { own.find(|h| os::title(*h).to_lowercase().contains(&title.to_lowercase())) };
    Ok((pid, win, who))
}

// All windows of the program a process belongs to: some, like Explorer, spread them over several.
fn own_windows(pid: i32) -> Vec<HWND> {
    let me = os::exe(pid as u32);
    let store = os::program(pid as u32) == "applicationframehost";
    os::tops().into_iter().filter(|h| os::proper(*h)).filter(|h| {
        let p = os::owner(*h);
        p as i32 == pid || !store && me.is_some() && os::exe(p) == me
    }).collect()
}

// A window goes to a place, in points. Windows counts an edge that cannot be seen along, so that is added.
fn put(h: HWND, x: f64, y: f64, wide: f64, high: f64) -> bool {
    unsafe {
        if IsIconic(h).as_bool() || os::maximized(h) {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let (a, b) = (os::pixels((x, y)), os::pixels((x + wide, y + high)));
        let set = || {
            let mut r = Default::default();
            let _ = GetWindowRect(h, &mut r);
            let f = os::frame(h);
            let (l, t, r, b2) = (f.left - r.left, f.top - r.top, r.right - f.right, r.bottom - f.bottom);
            SetWindowPos(h, None, a.x - l, a.y - t, b.x - a.x + l + r, b.y - a.y + t + b2, SWP_NOZORDER | SWP_NOACTIVATE).is_ok()
        };
        // Twice: on another screen the edge can have another size.
        set() && set()
    }
}

fn beside(one: &str, other: &str) -> Result<String, String> {
    let (left, first, a) = pick(one, "")?;
    let (_, second, b) = pick(other, "")?;
    let same = a == b;
    let mut all = if same { own_windows(left) } else { Vec::new() }.into_iter();
    let (Some(first), Some(second)) = (if same { all.next() } else { first }, if same { all.next() } else { second }) else {
        return Err(if same { format!("{a} has only one window") } else { format!("{a} and {b} do not both have a window") });
    };
    let (x, y, wide, high) = mac::visible();
    let half = (wide / 2.0).floor();
    let ok = put(first, x, y, half, high) & put(second, x + half, y, wide - half, high);
    os::raise(second);
    os::raise(first);
    if ok { Ok(format!("{a} is left of {b}")) } else { Err(format!("One of them would not let its window do that: {a}, {b}")) }
}

// Windows that Dive took out of sight, to bring back.
static HIDDEN: Mutex<Vec<u32>> = Mutex::new(Vec::new());

fn hide(all: &[HWND]) -> bool {
    let mut hidden = lock(&HIDDEN);
    all.iter().filter(|h| !unsafe { IsIconic(**h) }.as_bool()).fold(false, |_, h| {
        hidden.retain(|x| *x != os::number(*h));
        hidden.push(os::number(*h));
        unsafe {
            let _ = ShowWindow(*h, SW_MINIMIZE);
        }
        true
    })
}

fn unhide(is: impl Fn(HWND) -> bool) -> Option<HWND> {
    let mut hidden = lock(&HIDDEN);
    let (mine, others): (Vec<u32>, Vec<u32>) = hidden.iter().copied().partition(|h| is(os::hwnd(*h)));
    *hidden = others;
    let mine: Vec<HWND> = mine.into_iter().map(os::hwnd).filter(|h| unsafe { IsIconic(*h) }.as_bool()).collect();
    mine.iter().for_each(|h| set(*h, SW_RESTORE));
    mine.last().copied()
}

// Browsers and Explorer fill the whole screen with this key, and go back with it.
fn full(h: HWND) -> bool {
    let (_, _, w, t) = mac::screen();
    let at = os::points(os::frame(h));
    let covers = || at[0] <= 1.0 && at[1] <= 1.0 && at[2] >= w - 2.0 && at[3] >= t - 2.0;
    if covers() && !os::maximized(h) {
        return true;
    }
    if (browses(h) || os::program(os::owner(h)) == "explorer") && os::raise(h) {
        return mac::press_keys("f11", 1).is_ok();
    }
    set(h, SW_MAXIMIZE);
    true
}

pub fn window(a: &Value) -> Result<String, String> {
    let s = |k: &str| a[k].as_str().unwrap_or("").trim();
    let to = s("do");
    if to == "beside" {
        return if s("with").is_empty() { Err("Beside which app? Give with".into()) } else { beside(s("app"), s("with")) };
    }
    if to == "list" {
        let all: Vec<String> = mac::owners()
            .into_iter()
            .filter_map(|(pid, n)| {
                let titles: Vec<String> = os::tops().into_iter().filter(|h| os::proper(*h) && os::owner(*h) as i32 == pid).map(|h| format!("\"{}\"{}", os::title(h), if unsafe { IsIconic(h) }.as_bool() { " (minimized)" } else { "" })).collect();
                (!titles.is_empty()).then(|| format!("{n}: {}", titles.join(", ")))
            })
            .collect();
        return Ok(if all.is_empty() { "No windows are open".into() } else { all.join("; ") });
    }
    if s("app") == "*" {
        if !["hide", "show", "minimize"].contains(&to) {
            return Err("For all apps at once only hide, show and minimize work".into());
        }
        if to == "show" {
            unhide(|_| true);
            return Ok("Hidden windows are back".into());
        }
        let me = std::process::id();
        hide(&os::tops().into_iter().filter(|h| os::proper(*h) && os::owner(*h) != me).rev().collect::<Vec<_>>());
        return Ok("All windows are out of sight".into());
    }
    let (pid, win, who) = pick(s("app"), s("title"))?;
    if to == "hide" {
        hide(&own_windows(pid));
        return Ok(format!("{who}: hide"));
    }
    let w = win.ok_or(format!("{who} has no such window"))?;
    let (sx, sy, sw, shh) = mac::visible();
    let half = ((sw / 2.0).floor(), (shh / 2.0).floor());
    let place = |x: f64, y: f64, wide: f64, high: f64| put(w, x, y, wide, high);
    let ok = match to {
        "front" => os::raise(w),
        "show" => os::raise(unhide(|h| os::owner(h) as i32 == pid).unwrap_or(w)),
        "minimize" => {
            set(w, SW_MINIMIZE);
            unsafe { IsIconic(w) }.as_bool()
        }
        "restore" => {
            set(w, SW_RESTORE);
            os::raise(w)
        }
        "close" => unsafe { PostMessageW(Some(w), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok(),
        "fullscreen" => full(w),
        "fill" => {
            set(w, SW_MAXIMIZE);
            os::maximized(w) || place(sx, sy, sw, shh)
        }
        "left" => place(sx, sy, half.0, shh),
        "right" => place(sx + half.0, sy, sw - half.0, shh),
        "top" => place(sx, sy, sw, half.1),
        "bottom" => place(sx, sy + half.1, sw, shh - half.1),
        "top_left" => place(sx, sy, half.0, half.1),
        "top_right" => place(sx + half.0, sy, sw - half.0, half.1),
        "bottom_left" => place(sx, sy + half.1, half.0, shh - half.1),
        "bottom_right" => place(sx + half.0, sy + half.1, sw - half.0, shh - half.1),
        "center" => place(sx + sw * 0.15, sy + shh * 0.1, sw * 0.7, shh * 0.8),
        "place" => {
            let n = |k: &str| a[k].as_f64();
            let k = mac::scale();
            let now = os::points(os::frame(w));
            let spot = n("x").zip(n("y")).map(|(x, y)| (x * k, y * k));
            let size = n("w").zip(n("h")).filter(|(w, h)| *w > 40.0 && *h > 40.0).map(|(w, h)| (w * k, h * k));
            let ((x, y), (wide, high)) = (spot.unwrap_or((now[0], now[1])), size.unwrap_or((now[2], now[3])));
            spot.is_some() | size.is_some() && place(x, y, wide, high)
        }
        other => return Err(format!("Unknown: {other}")),
    };
    if ok { Ok(format!("{who}: {to}")) } else { Err(format!("{who} would not let its window do that")) }
}

// Where every window is, to put it back there later.
pub fn layout() -> Vec<Value> {
    let mut all = Vec::new();
    for (pid, name) in mac::owners() {
        for h in os::tops().into_iter().filter(|h| os::proper(*h) && os::owner(*h) as i32 == pid && !unsafe { IsIconic(*h) }.as_bool()) {
            let title = os::title(h);
            // What a private window is called stays out of the file.
            let title = if crate::private::is(&name, &title) { String::new() } else { title };
            all.push(json!({ "app": name, "title": title, "at": os::points(os::frame(h)), "full": os::maximized(h) }));
        }
    }
    all
}

// Puts the windows back, opening the apps that are gone. Gives how many are in place, and which apps have no window for it.
pub fn arrange(saved: &[Value], stop: &dyn Fn() -> bool) -> (usize, Vec<String>) {
    let mut names: Vec<&str> = saved.iter().filter_map(|w| w["app"].as_str()).collect();
    names.dedup();
    let pid = |name: &str| mac::owners().into_iter().find(|(_, n)| n == name).map(|o| o.0);
    let opened: Vec<&str> = names.iter().copied().filter(|n| pid(n).is_none() && mac::open_app(n).is_ok()).collect();
    let until = Instant::now() + Duration::from_secs(if opened.is_empty() { 0 } else { 10 });
    while Instant::now() < until && !stop() && opened.iter().any(|n| pid(n).is_none()) {
        std::thread::sleep(Duration::from_millis(200));
    }
    let (mut placed, mut missing) = (0, Vec::new());
    for name in names {
        if stop() {
            break;
        }
        let mut free = pid(name).map(own_windows).unwrap_or_default();
        let mut mine: Vec<&Value> = saved.iter().filter(|w| w["app"] == name).collect();
        // Those that are still called the same first; the others take what is left.
        let known = |w: &HWND, s: &Value| s["title"].as_str().is_some_and(|t| !t.is_empty() && os::title(*w) == t);
        mine.sort_by_key(|s| !free.iter().any(|w| known(w, s)));
        let before = placed;
        for s in mine {
            if free.is_empty() {
                break;
            }
            let w = free.remove(free.iter().position(|w| known(w, s)).unwrap_or(0));
            let n = |i: usize| s["at"][i].as_f64().unwrap_or(0.0);
            let moved = s["full"] == true || put(w, n(0), n(1), n(2), n(3));
            if s["full"] == true {
                set(w, SW_MAXIMIZE);
            }
            placed += usize::from(moved);
        }
        if placed == before {
            missing.push(name.to_string());
        }
    }
    (placed, missing)
}

static TINTED: AtomicBool = AtomicBool::new(false);

// Windows wants all questions about the colors from one thread, and drops them by itself when Dive quits.
fn tint(m: [f32; 25]) -> bool {
    type Asks = ([f32; 25], Sender<bool>);
    static TO: OnceLock<Mutex<Sender<Asks>>> = OnceLock::new();
    let to = TO.get_or_init(|| {
        let (tx, rx) = channel::<Asks>();
        std::thread::spawn(move || {
            let ready = unsafe { MagInitialize() }.as_bool();
            for (m, back) in rx {
                let _ = back.send(ready && unsafe { MagSetFullscreenColorEffect(&MAGCOLOREFFECT { transform: m }) }.as_bool());
            }
        });
        Mutex::new(tx)
    });
    let (tx, rx) = channel();
    lock(to).send((m, tx)).is_ok() && rx.recv_timeout(Duration::from_secs(2)) == Ok(true)
}

// Each color times something, plus something.
fn colors(times: [f32; 3], plus: [f32; 3]) -> [f32; 25] {
    let mut m = [0f32; 25];
    for i in 0..3 {
        m[i * 6] = times[i];
        m[20 + i] = plus[i];
    }
    (m[18], m[24]) = (1.0, 1.0);
    m
}

// The colors of the whole screen, live, whatever is on it.
pub fn filter(a: &Value) -> Result<String, String> {
    let kind = a["kind"].as_str().unwrap_or("");
    let much = a["amount"].as_f64().unwrap_or(match kind {
        "dim" => 50.0,
        _ => 60.0,
    });
    let much = (much.clamp(0.0, 95.0) / 100.0) as f32;
    let ok = match kind {
        "off" => {
            plain();
            return Ok("The screen has its own colors again".into());
        }
        "invert" => tint(colors([-1.0; 3], [1.0; 3])),
        "dim" => tint(colors([1.0 - much; 3], [0.0; 3])),
        "contrast" => tint(colors([1.0 + much; 3], [-much / 2.0; 3])),
        "brighten" => tint(colors([1.0 + much; 3], [0.0; 3])),
        "tint" => {
            let c = match crate::ink::color(a["color"].as_str().unwrap_or("")) {
                Some(crate::ink::Paint::One(c)) => c,
                _ => return Err("Give one color, like orange or #ff8800".into()),
            };
            let most = c.iter().fold(1.0f64, |m, v| m.max(*v));
            tint(colors(c.map(|v| 1.0 - much * (1.0 - (v / most) as f32)), [0.0; 3]))
        }
        _ => return Err("Give invert, dim, brighten, tint, contrast or off".into()),
    };
    TINTED.store(ok, SeqCst);
    if ok { Ok(format!("The whole screen: {kind}. {}", crate::paint::UNSEEN)) } else { Err("Windows would not change the screen's colors".into()) }
}

pub fn plain() -> bool {
    let was = TINTED.swap(false, SeqCst);
    if was {
        tint(colors([1.0; 3], [0.0; 3]));
    }
    was
}

// The words right at a point and those close by, read from a picture of the screen, for apps that do not describe themselves.
pub fn read_at(x: f64, y: f64) -> (Vec<String>, Vec<String>) {
    let (area, at) = around((x, y), mac::screen());
    let Some(p) = crate::view::part(area) else { return Default::default() };
    let k = p.w as f64 / area[2];
    let words = crate::ink::words(&p, false);
    let close = |w: &crate::ink::Word| w.at.x < (at.0 + 60.0) * k && w.at.x + w.at.w > (at.0 - 60.0) * k;
    let beside = runs(&words).into_iter().filter(|r| r.clone().any(|i| close(&words[i]))).map(|r| said(&words, r)).collect();
    (near(&words, (at.0 * k, at.1 * k)), beside)
}

// A small area around a point, cut off at the edge of the screen, and where in it the point is.
fn around((x, y): (f64, f64), (sx, sy, sw, sh): (f64, f64, f64, f64)) -> ([f64; 4], (f64, f64)) {
    let (l, t) = ((x - 130.0).max(sx).floor(), (y - 26.0).max(sy).floor());
    let (r, b) = ((x + 130.0).min(sx + sw).ceil(), (y + 26.0).min(sy + sh).ceil());
    ([l, t, (r - l).max(1.0), (b - t).max(1.0)], (x - l, y - t))
}

// Words that belong together: side by side on one line.
fn runs(words: &[crate::ink::Word]) -> Vec<std::ops::Range<usize>> {
    let mut all: Vec<std::ops::Range<usize>> = Vec::new();
    for (i, w) in words.iter().enumerate() {
        let before = i.checked_sub(1).map(|b| &words[b]);
        match all.last_mut() {
            Some(r) if before.is_some_and(|b| b.line == w.line && w.at.x - b.at.x - b.at.w < b.at.h.max(w.at.h) * 0.8) => r.end = i + 1,
            _ => all.push(i..i + 1),
        }
    }
    all
}

fn said(words: &[crate::ink::Word], r: std::ops::Range<usize>) -> String {
    words[r].iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
}

// The word at a point of a picture, together with its neighbours.
pub fn near(words: &[crate::ink::Word], (x, y): (f64, f64)) -> Vec<String> {
    let on = |w: &crate::ink::Word| {
        let slack = w.at.h * 0.9;
        x >= w.at.x - slack && x <= w.at.x + w.at.w + slack && y >= w.at.y - slack && y <= w.at.y + w.at.h + slack
    };
    runs(words).into_iter().find(|r| words[r.clone()].iter().any(on)).map(|r| said(words, r)).into_iter().collect()
}

pub const SLOW: Duration = Duration::from_millis(400);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_pressed_twice() {
        assert!(pressed(0) && NO_ANSWER.iter().all(|e| pressed(*e)) && pressed(0x8000_4005));
        assert!(UNABLE.iter().all(|e| !pressed(*e)));
    }

    #[test]
    fn what_is_missing_is_simply_not_there() {
        // These ask whatever is on the screen now; any answer will do.
        focus();
        for (x, y) in [(0.0, 0.0), (300.0, 300.0), (-50.0, 99999.0)] {
            at(x, y);
        }
        assert!(things(-1, SLOW).0.is_empty() && menus(-1, SLOW).0.is_empty());
        assert!(window(&json!({ "do": "front", "app": "No Such App 123" })).is_err() && window(&json!({ "do": "nonsense" })).is_err());
    }

    #[test]
    fn the_shortcut_is_no_part_of_the_name() {
        assert_eq!((clean("Save\tCtrl+S"), clean(" Open ")), ("Save".into(), "Open".into()));
    }

    #[test]
    fn a_sent_message_is_no_failure() {
        assert_eq!((took("Hello Tom", "Hello Tom"), took("one\ntwo", "one\ntwo\n"), took("yes\n", "said yes")), (Some(Ok(())), Some(Ok(())), Some(Ok(()))));
        assert_eq!((took("five more minutes\n", "\u{feff}"), took("five more minutes\n", ""), took("Hello", "\u{feff}"), took("yes\n", "Message Tom")), (None, None, None, None));
        assert_eq!(took("Hello", "Search"), Some(Err("Search".into())));
    }

    #[test]
    fn a_click_at_the_edge_is_still_in_the_picture() {
        let screen = (0.0, 0.0, 1512.0, 982.0);
        assert_eq!(around((600.0, 400.0), screen), ([470.0, 374.0, 260.0, 52.0], (130.0, 26.0)));
        assert_eq!(around((70.0, 10.0), screen), ([0.0, 0.0, 200.0, 36.0], (70.0, 10.0)));
        assert_eq!(around((1500.0, 980.0), screen), ([1370.0, 954.0, 142.0, 28.0], (130.0, 26.0)));
    }

    #[test]
    fn a_word_is_read_with_its_neighbours() {
        let w = |text: &str, line, x: f64| crate::ink::Word { text: text.into(), line, at: crate::face::Rect { x, y: line as f64 * 40.0, w: 50.0, h: 16.0 } };
        let all = [w("Place", 1, 100.0), w("your", 1, 156.0), w("order", 1, 212.0), w("Back", 1, 400.0), w("Total", 2, 100.0)];
        assert_eq!(near(&all, (180.0, 48.0)), ["Place your order"]);
        assert_eq!(near(&all, (420.0, 48.0)), ["Back"]);
        assert!(near(&all, (600.0, 48.0)).is_empty());
    }
}
