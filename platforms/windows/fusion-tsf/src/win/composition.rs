use std::mem::ManuallyDrop;
use std::ptr;

use windows::Win32::Foundation::{E_FAIL, HWND, RECT};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Variant::{VARIANT, VT_EMPTY, VT_I4, VT_UNKNOWN, VariantClear};
use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows::Win32::UI::TextServices::*;
use windows::Win32::UI::WindowsAndMessaging::{
    ES_PASSWORD, GWL_STYLE, GetClassNameW, GetWindowLongW,
};
use windows::core::{BOOL, Interface, Result};

use crate::state::MAX_CONTEXT;

use super::note_error;

pub fn selection(context: &ITfContext, cookie: u32) -> Result<ITfRange> {
    let mut selection = TF_SELECTION::default();
    let mut count = 0;
    let result = unsafe {
        context.GetSelection(
            cookie,
            TF_DEFAULT_SELECTION,
            std::slice::from_mut(&mut selection),
            &mut count,
        )
    };
    let range = ManuallyDrop::into_inner(selection.range);
    result?;
    range.filter(|_| count == 1).ok_or_else(|| E_FAIL.into())
}

fn select_end(context: &ITfContext, cookie: u32, range: &ITfRange) -> Result<()> {
    unsafe {
        let range = range.Clone()?;
        range.Collapse(cookie, TF_ANCHOR_END)?;
        let mut selection = TF_SELECTION {
            range: ManuallyDrop::new(Some(range)),
            style: TF_SELECTIONSTYLE {
                ase: TF_AE_NONE,
                fInterimChar: BOOL(0),
            },
        };
        let result = context.SetSelection(cookie, std::slice::from_ref(&selection));
        ManuallyDrop::drop(&mut selection.range);
        result
    }
}

pub fn at_composition_end(
    selection: &ITfRange,
    cookie: u32,
    composition: &ITfComposition,
) -> Result<bool> {
    at_range_end(selection, cookie, &unsafe { composition.GetRange()? })
}

pub fn at_range_end(selection: &ITfRange, cookie: u32, range: &ITfRange) -> Result<bool> {
    unsafe {
        Ok(selection.CompareStart(cookie, range, TF_ANCHOR_END)? == 0
            && selection.CompareEnd(cookie, range, TF_ANCHOR_END)? == 0)
    }
}

pub fn start(
    context: &ITfContext,
    cookie: u32,
    sink: &ITfCompositionSink,
) -> Result<ITfComposition> {
    unsafe {
        let insert: ITfInsertAtSelection = context.cast()?;
        let range = insert.InsertTextAtSelection(cookie, TF_IAS_QUERYONLY, &[])?;
        let service: ITfContextComposition = context.cast()?;
        service.StartComposition(cookie, &range, sink)
    }
}

pub fn replace(
    context: &ITfContext,
    cookie: u32,
    composition: &ITfComposition,
    text: &str,
    atom: Option<u32>,
) -> Result<()> {
    let range = unsafe { composition.GetRange()? };
    write(context, cookie, &range, text, atom, 0).map(|_| ())
}

pub fn write(
    context: &ITfContext,
    cookie: u32,
    range: &ITfRange,
    text: &str,
    atom: Option<u32>,
    delete_units: usize,
) -> Result<ITfRange> {
    let range = unsafe { range.Clone()? };
    if delete_units != 0 {
        shift_back(&range, cookie, delete_units as i32)?;
    }
    let text: Vec<u16> = text.encode_utf16().collect();
    unsafe { range.SetText(cookie, 0, &text)? };
    note_error(
        "composition-underline",
        set_attribute(context, cookie, &range, atom),
    );
    note_error("composition-caret", select_end(context, cookie, &range));
    Ok(range)
}

fn shift_back(range: &ITfRange, cookie: u32, units: i32) -> Result<()> {
    let mut moved = 0;
    unsafe { range.ShiftStart(cookie, -units, &mut moved, ptr::null())? };
    if moved != -units {
        return Err(E_FAIL.into());
    }
    Ok(())
}

pub fn punctuation_suffix(committed: &ITfRange, cookie: u32, text: &str) -> Result<ITfRange> {
    let range = unsafe { committed.Clone()? };
    unsafe {
        range.Collapse(cookie, TF_ANCHOR_END)?;
        shift_back(&range, cookie, text.encode_utf16().count() as i32)?;
        range.SetGravity(cookie, TF_GRAVITY_FORWARD, TF_GRAVITY_BACKWARD)?;
    }
    Ok(range)
}

pub fn at_punctuation_end(
    selection: &ITfRange,
    cookie: u32,
    range: &ITfRange,
    expected: &str,
    read_text: bool,
) -> Result<bool> {
    unsafe {
        if selection.CompareStart(cookie, range, TF_ANCHOR_END)? != 0
            || selection.CompareEnd(cookie, range, TF_ANCHOR_END)? != 0
        {
            return Ok(false);
        }
        let suffix = punctuation_suffix(selection, cookie, expected)?;
        if suffix.CompareStart(cookie, range, TF_ANCHOR_START)? != 0 {
            return Ok(false);
        }
        if !read_text {
            return Ok(true);
        }
        let expected: Vec<u16> = expected.encode_utf16().collect();
        let mut text = vec![0; expected.len()];
        let mut count = 0;
        suffix.GetText(cookie, 0, &mut text, &mut count)?;
        Ok(count as usize == expected.len() && text == expected)
    }
}

pub fn clear_attribute(
    context: &ITfContext,
    cookie: u32,
    composition: &ITfComposition,
) -> Result<()> {
    unsafe { set_attribute(context, cookie, &composition.GetRange()?, None) }
}

fn set_attribute(
    context: &ITfContext,
    cookie: u32,
    range: &ITfRange,
    atom: Option<u32>,
) -> Result<()> {
    unsafe {
        let property = context.GetProperty(&GUID_PROP_ATTRIBUTE)?;
        if let Some(atom) = atom {
            let mut value = VARIANT::default();
            let inner = &mut *value.Anonymous.Anonymous;
            inner.vt = VT_I4;
            inner.Anonymous.lVal = atom as i32;
            property.SetValue(cookie, range, &value)
        } else {
            property.Clear(cookie, range)
        }
    }
}

pub fn before(range: &ITfRange, cookie: u32) -> Result<String> {
    unsafe {
        let range = range.Clone()?;
        range.Collapse(cookie, TF_ANCHOR_START)?;
        let mut moved = 0;
        range.ShiftStart(cookie, -(MAX_CONTEXT as i32), &mut moved, ptr::null())?;
        let mut buffer = [0; MAX_CONTEXT];
        let mut count = 0;
        range.GetText(cookie, 0, &mut buffer, &mut count)?;
        let text = buffer.get(..count as usize).ok_or(E_FAIL)?;
        // A bounded UTF-16 range can start in the middle of a supplementary character.
        let start = usize::from(
            text.first()
                .is_some_and(|code| (0xdc00..=0xdfff).contains(code)),
        );
        Ok(String::from_utf16_lossy(&text[start..]))
    }
}

pub fn start_anchor(
    context: &ITfContext,
    cookie: u32,
    composition: &ITfComposition,
) -> Result<Option<(HWND, RECT)>> {
    range_anchor(context, cookie, &unsafe { composition.GetRange()? })
}

pub fn range_anchor(
    context: &ITfContext,
    cookie: u32,
    range: &ITfRange,
) -> Result<Option<(HWND, RECT)>> {
    unsafe {
        let view = context.GetActiveView()?;
        let range = range.Clone()?;
        range.Collapse(cookie, TF_ANCHOR_START)?;
        let (mut rect, mut clipped) = (RECT::default(), BOOL(0));
        view.GetTextExt(cookie, &range, &mut rect, &mut clipped)?;
        if rect == RECT::default() || clipped.as_bool() {
            return Ok(None);
        }
        Ok(Some((view.GetWnd().unwrap_or_default(), rect)))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Privacy {
    Normal,
    Unknown,
    Protected,
}

impl Privacy {
    pub fn allows_context(self) -> bool {
        self == Self::Normal
    }
}

struct ScopeVariant(VARIANT);

impl Drop for ScopeVariant {
    fn drop(&mut self) {
        unsafe {
            let _ = VariantClear(&mut self.0);
        }
    }
}

struct ScopeArray(*mut InputScope);

impl Drop for ScopeArray {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0.cast())) }
    }
}

fn native_password_box() -> bool {
    let window = unsafe { GetFocus() };
    let mut class = [0; 32];
    let len = unsafe { GetClassNameW(window, &mut class) };
    let name = String::from_utf16_lossy(&class[..len as usize]).to_ascii_lowercase();
    (name == "edit" || name.starts_with("richedit"))
        && unsafe { GetWindowLongW(window, GWL_STYLE) } & ES_PASSWORD != 0
}

pub fn privacy(context: &ITfContext, range: &ITfRange, cookie: u32) -> Privacy {
    if native_password_box() {
        return Privacy::Protected;
    }
    let result: Result<Privacy> = (|| unsafe {
        let property = context.GetAppProperty(&GUID_PROP_INPUTSCOPE)?;
        let value = ScopeVariant(property.GetValue(cookie, range)?);
        let value = &*value.0.Anonymous.Anonymous;
        if value.vt == VT_EMPTY {
            return Ok(Privacy::Normal);
        }
        if value.vt != VT_UNKNOWN {
            return Ok(Privacy::Unknown);
        }
        let scope: ITfInputScope = value.Anonymous.punkVal.as_ref().ok_or(E_FAIL)?.cast()?;
        let (mut scopes, mut count) = (ScopeArray(ptr::null_mut()), 0);
        scope.GetInputScopes(&mut scopes.0, &mut count)?;
        if count == 0 {
            return Ok(Privacy::Normal);
        }
        if scopes.0.is_null() || count > 256 {
            return Ok(Privacy::Unknown);
        }
        Ok(classify_scopes(std::slice::from_raw_parts(
            scopes.0,
            count as usize,
        )))
    })();
    result.unwrap_or(Privacy::Unknown)
}

fn classify_scopes(scopes: &[InputScope]) -> Privacy {
    if scopes.iter().any(|scope| {
        matches!(
            *scope,
            IS_PASSWORD
                | IS_NUMERIC_PASSWORD
                | IS_NUMERIC_PIN
                | IS_ALPHANUMERIC_PIN
                | IS_ALPHANUMERIC_PIN_SET
        )
    }) {
        Privacy::Protected
    } else if scopes.contains(&IS_PRIVATE) {
        Privacy::Unknown
    } else {
        Privacy::Normal
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_and_pin_scopes_skip_context_and_learning() {
        assert!(classify_scopes(&[IS_DEFAULT]).allows_context());
        for scope in [
            IS_PASSWORD,
            IS_NUMERIC_PASSWORD,
            IS_NUMERIC_PIN,
            IS_ALPHANUMERIC_PIN,
            IS_ALPHANUMERIC_PIN_SET,
        ] {
            assert!(classify_scopes(&[IS_DEFAULT, scope]) == Privacy::Protected);
            assert!(classify_scopes(&[IS_PRIVATE, scope]) == Privacy::Protected);
            assert!(classify_scopes(&[scope, IS_PRIVATE]) == Privacy::Protected);
        }
        assert!(!Privacy::Unknown.allows_context());
    }

    #[test]
    fn private_scope_allows_input_without_context_or_learning() {
        let privacy = classify_scopes(&[IS_PRIVATE]);
        assert!(privacy != Privacy::Protected);
        assert!(!privacy.allows_context());
        assert!(!classify_scopes(&[IS_DEFAULT, IS_PRIVATE]).allows_context());
    }
}
