//! What a screen reader sees: the controls and words of the last frame, through Windows UI Automation.
//! Everything here runs on the window's own thread.
#![allow(non_upper_case_globals)] // names from the Windows headers
use crate::ui::{Node, Rect, Role};
use std::cell::RefCell;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::{ClientToScreen, ScreenToClient},
        System::{Com::SAFEARRAY, Ole::*, Variant::*},
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
    core::*,
};

#[derive(Default)]
struct State {
    hwnd: HWND,
    scale: f32,
    nodes: Vec<Node>,
    focus: Option<u64>,
    note: String,
    root: Option<IRawElementProviderSimple>,
    wants: Wants,
}
/// What the reader asked for since the last frame.
#[derive(Default)]
pub struct Wants {
    pub press: Vec<u64>,
    pub focus: Option<u64>,
    pub typed: Vec<(u64, String)>,
}
thread_local!(static STATE: RefCell<State> = RefCell::new(State::default()));
fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|s| f(&mut s.borrow_mut()))
}
fn gone() -> Error {
    Error::from(HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32))
}
fn none() -> Error {
    Error::empty()
}

/// Answers WM_GETOBJECT.
pub fn answer(h: HWND, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    if l.0 as i32 != UiaRootObjectId {
        return None;
    }
    let root = state(|s| {
        s.hwnd = h;
        s.root.get_or_insert_with(|| Root.into()).clone()
    });
    Some(unsafe { UiaReturnRawElementProvider(h, w, l, &root) })
}
/// The window is closing: readers let go of it.
pub fn close(h: HWND) {
    if state(|s| s.root.take()).is_some() {
        unsafe { UiaReturnRawElementProvider(h, WPARAM(0), LPARAM(0), None::<&IRawElementProviderSimple>) };
    }
}
/// Whether a reader is listening.
pub fn on() -> bool {
    state(|s| s.root.is_some())
}
pub fn wants() -> Wants {
    state(|s| std::mem::take(&mut s.wants))
}
/// After each frame. Costs nothing until a reader has asked for the window.
pub fn publish(nodes: &[Node], focus: Option<u64>, note: Option<&str>, scale: f32) {
    let Some(root) = state(|s| s.root.clone()) else { return };
    let focus = focus.filter(|f| nodes.iter().any(|n| n.key == *f));
    let (changed, moved, said) = state(|s| {
        let changed = s.nodes.len() != nodes.len() || s.nodes.iter().zip(nodes).any(|(a, b)| a.key != b.key);
        if s.nodes != nodes {
            s.nodes = nodes.to_vec();
        }
        let moved = s.focus != focus;
        let said = note.is_some_and(|n| n != s.note);
        (s.focus, s.scale) = (focus, scale);
        s.note = note.unwrap_or_default().into();
        (changed, moved, said)
    });
    // The state is free again here: Windows may call back into it at once.
    unsafe {
        if changed {
            let _ = UiaRaiseStructureChangedEvent(&root, StructureChangeType_ChildrenInvalidated, std::ptr::null_mut(), 0);
        }
        if let (true, Some(f)) = (moved, focus) {
            let part: IRawElementProviderSimple = Part(f).into();
            let _ = UiaRaiseAutomationEvent(&part, UIA_AutomationFocusChangedEventId);
        }
        if let (true, Some(n)) = (said, note) {
            let _ = UiaRaiseNotificationEvent(&root, NotificationKind_Other, NotificationProcessing_MostRecent, &BSTR::from(n), &BSTR::from("note"));
        }
    }
}

fn node(key: u64) -> Result<Node> {
    state(|s| s.nodes.iter().find(|n| n.key == key).cloned()).ok_or_else(gone)
}
fn neighbour(key: u64, by: isize) -> Result<IRawElementProviderFragment> {
    let k = state(|s| {
        let i = s.nodes.iter().position(|n| n.key == key)?;
        s.nodes.get(i.checked_add_signed(by)?).map(|n| n.key)
    });
    k.map(|k| Part(k).into()).ok_or_else(none)
}
fn on_screen(a: Rect) -> UiaRect {
    let (h, k) = state(|s| (s.hwnd, s.scale));
    let mut p = POINT::default();
    let _ = unsafe { ClientToScreen(h, &mut p) };
    UiaRect { left: p.x as f64 + (a.x * k) as f64, top: p.y as f64 + (a.y * k) as f64, width: (a.w * k) as f64, height: (a.h * k) as f64 }
}

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot)]
struct Root;

impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }
    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> {
        Err(none())
    }
    fn GetPropertyValue(&self, p: UIA_PROPERTY_ID) -> Result<VARIANT> {
        Ok(match p {
            UIA_NamePropertyId => BSTR::from("Overgrove").into(),
            UIA_ControlTypePropertyId => UIA_WindowControlTypeId.0.into(),
            _ => VARIANT::default(),
        })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        unsafe { UiaHostProviderFromHwnd(state(|s| s.hwnd)) }
    }
}
impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, d: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let k = state(|s| match d {
            NavigateDirection_FirstChild => s.nodes.first().map(|n| n.key),
            NavigateDirection_LastChild => s.nodes.last().map(|n| n.key),
            _ => None,
        });
        k.map(|k| Part(k).into()).ok_or_else(none)
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        Err(none())
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let (h, k) = state(|s| (s.hwnd, s.scale.max(0.5)));
        let mut r = RECT::default();
        unsafe { GetClientRect(h, &mut r)? };
        Ok(on_screen(crate::ui::r(0.0, 0.0, r.right as f32 / k, r.bottom as f32 / k)))
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Err(none())
    }
    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(self.to_interface())
    }
}
impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let (h, k) = state(|s| (s.hwnd, s.scale.max(0.5)));
        let mut p = POINT { x: x as i32, y: y as i32 };
        let _ = unsafe { ScreenToClient(h, &mut p) };
        let at = [p.x as f32 / k, p.y as f32 / k];
        // The smallest thing under the point: a button in a row, not the row.
        let hit = state(|s| s.nodes.iter().filter(|n| n.at.has(at)).min_by(|a, b| (a.at.w * a.at.h).total_cmp(&(b.at.w * b.at.h))).map(|n| n.key));
        Ok(hit.map_or_else(|| self.to_interface(), |k| Part(k).into()))
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        state(|s| s.focus).map(|k| Part(k).into()).ok_or_else(none)
    }
}

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IInvokeProvider, IToggleProvider, IValueProvider, ISelectionItemProvider)]
struct Part(u64);

impl IRawElementProviderSimple_Impl for Part_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }
    fn GetPatternProvider(&self, p: UIA_PATTERN_ID) -> Result<IUnknown> {
        let n = node(self.0)?;
        match p {
            UIA_InvokePatternId if n.role == Role::Button => Ok(self.to_interface::<IInvokeProvider>().cast()?),
            UIA_TogglePatternId if n.role == Role::Switch => Ok(self.to_interface::<IToggleProvider>().cast()?),
            UIA_ValuePatternId if n.role == Role::Field => Ok(self.to_interface::<IValueProvider>().cast()?),
            UIA_SelectionItemPatternId if n.role == Role::Button && n.on.is_some() => Ok(self.to_interface::<ISelectionItemProvider>().cast()?),
            _ => Err(none()),
        }
    }
    fn GetPropertyValue(&self, p: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let n = node(self.0)?;
        let control = n.role != Role::Text;
        Ok(match p {
            UIA_NamePropertyId => BSTR::from(n.name.as_str()).into(),
            UIA_ControlTypePropertyId => match n.role {
                Role::Button | Role::Switch => UIA_ButtonControlTypeId,
                Role::Field => UIA_EditControlTypeId,
                Role::Text => UIA_TextControlTypeId,
            }.0.into(),
            UIA_IsKeyboardFocusablePropertyId => control.into(),
            UIA_HasKeyboardFocusPropertyId => (state(|s| s.focus) == Some(self.0)).into(),
            UIA_IsEnabledPropertyId | UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => true.into(),
            UIA_AutomationIdPropertyId => BSTR::from(format!("{:x}", self.0)).into(),
            _ => VARIANT::default(),
        })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        Err(none())
    }
}
impl IRawElementProviderFragment_Impl for Part_Impl {
    fn Navigate(&self, d: NavigateDirection) -> Result<IRawElementProviderFragment> {
        match d {
            NavigateDirection_Parent => Ok(Root.into()),
            NavigateDirection_NextSibling => neighbour(self.0, 1),
            NavigateDirection_PreviousSibling => neighbour(self.0, -1),
            _ => Err(none()),
        }
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        unsafe {
            let a = SafeArrayCreateVector(VT_I4, 0, 3);
            if a.is_null() {
                return Err(E_OUTOFMEMORY.into());
            }
            for (i, v) in [UiaAppendRuntimeId as i32, (self.0 >> 32) as i32, self.0 as i32].iter().enumerate() {
                SafeArrayPutElement(a, &(i as i32), v as *const i32 as _)?;
            }
            Ok(a)
        }
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        Ok(on_screen(node(self.0)?.at))
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Err(none())
    }
    fn SetFocus(&self) -> Result<()> {
        state(|s| s.wants.focus = Some(self.0));
        Ok(())
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Root.into())
    }
}
impl Part_Impl {
    fn press(&self) -> Result<()> {
        node(self.0)?;
        state(|s| s.wants.press.push(self.0));
        Ok(())
    }
}
impl IInvokeProvider_Impl for Part_Impl {
    fn Invoke(&self) -> Result<()> {
        self.press()
    }
}
impl IToggleProvider_Impl for Part_Impl {
    fn Toggle(&self) -> Result<()> {
        self.press()
    }
    fn ToggleState(&self) -> Result<ToggleState> {
        Ok(if node(self.0)?.on == Some(true) { ToggleState_On } else { ToggleState_Off })
    }
}
impl ISelectionItemProvider_Impl for Part_Impl {
    fn Select(&self) -> Result<()> {
        self.press()
    }
    fn AddToSelection(&self) -> Result<()> {
        self.press()
    }
    fn RemoveFromSelection(&self) -> Result<()> {
        Err(HRESULT(UIA_E_INVALIDOPERATION as i32).into())
    }
    fn IsSelected(&self) -> Result<BOOL> {
        Ok((node(self.0)?.on == Some(true)).into())
    }
    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        Ok(Root.into())
    }
}
impl IValueProvider_Impl for Part_Impl {
    fn SetValue(&self, v: &PCWSTR) -> Result<()> {
        node(self.0)?;
        let v = unsafe { v.to_string() }.unwrap_or_default();
        state(|s| s.wants.typed.push((self.0, v.chars().filter(|c| !c.is_control()).take(1000).collect())));
        Ok(())
    }
    fn Value(&self) -> Result<BSTR> {
        Ok(BSTR::from(node(self.0)?.value.as_str()))
    }
    fn IsReadOnly(&self) -> Result<BOOL> {
        Ok(false.into())
    }
}
