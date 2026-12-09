use std::cell::Cell;

use windows::Win32::Foundation::{E_INVALIDARG, E_POINTER, S_FALSE};
use windows::Win32::UI::TextServices::*;
use windows::core::{BOOL, BSTR, GUID, Result, implement};

use super::{DISPLAY_ATTRIBUTE, ModuleRef, boundary};

const UNDERLINE: TF_DISPLAYATTRIBUTE = TF_DISPLAYATTRIBUTE {
    crText: TF_DA_COLOR {
        r#type: TF_CT_NONE,
        Anonymous: TF_DA_COLOR_0 { nIndex: 0 },
    },
    crBk: TF_DA_COLOR {
        r#type: TF_CT_NONE,
        Anonymous: TF_DA_COLOR_0 { nIndex: 0 },
    },
    crLine: TF_DA_COLOR {
        r#type: TF_CT_NONE,
        Anonymous: TF_DA_COLOR_0 { nIndex: 0 },
    },
    lsStyle: TF_LS_SOLID,
    fBoldLine: BOOL(0),
    bAttr: TF_ATTR_INPUT,
};

#[implement(ITfDisplayAttributeInfo, Agile = false)]
struct AttributeInfo {
    value: Cell<TF_DISPLAYATTRIBUTE>,
    _module: ModuleRef,
}

fn new_attribute() -> ITfDisplayAttributeInfo {
    AttributeInfo {
        value: Cell::new(UNDERLINE),
        _module: ModuleRef::new(),
    }
    .into()
}

pub fn attribute_info(guid: *const GUID) -> Result<ITfDisplayAttributeInfo> {
    match unsafe { guid.as_ref() } {
        None => Err(E_POINTER.into()),
        Some(guid) if *guid == DISPLAY_ATTRIBUTE => Ok(new_attribute()),
        Some(_) => Err(E_INVALIDARG.into()),
    }
}

impl ITfDisplayAttributeInfo_Impl for AttributeInfo_Impl {
    fn GetGUID(&self) -> Result<GUID> {
        boundary("GetAttributeGUID", || Ok(DISPLAY_ATTRIBUTE))
    }

    fn GetDescription(&self) -> Result<BSTR> {
        boundary("GetAttributeDescription", || {
            Ok(BSTR::from("融合输入法组字"))
        })
    }

    fn GetAttributeInfo(&self, value: *mut TF_DISPLAYATTRIBUTE) -> Result<()> {
        boundary("GetAttributeInfo", || {
            if value.is_null() {
                return Err(E_POINTER.into());
            }
            unsafe { value.write(self.value.get()) };
            Ok(())
        })
    }

    fn SetAttributeInfo(&self, value: *const TF_DISPLAYATTRIBUTE) -> Result<()> {
        boundary("SetAttributeInfo", || {
            self.value.set(*unsafe { value.as_ref() }.ok_or(E_POINTER)?);
            Ok(())
        })
    }

    fn Reset(&self) -> Result<()> {
        boundary("ResetAttribute", || {
            self.value.set(UNDERLINE);
            Ok(())
        })
    }
}

#[implement(IEnumTfDisplayAttributeInfo, Agile = false)]
struct AttributeEnum {
    consumed: Cell<bool>,
    _module: ModuleRef,
}

pub fn enumerate(consumed: bool) -> IEnumTfDisplayAttributeInfo {
    AttributeEnum {
        consumed: Cell::new(consumed),
        _module: ModuleRef::new(),
    }
    .into()
}

impl IEnumTfDisplayAttributeInfo_Impl for AttributeEnum_Impl {
    fn Clone(&self) -> Result<IEnumTfDisplayAttributeInfo> {
        boundary("CloneAttributeEnum", || Ok(enumerate(self.consumed.get())))
    }

    fn Next(
        &self,
        count: u32,
        items: *mut Option<ITfDisplayAttributeInfo>,
        fetched: *mut u32,
    ) -> Result<()> {
        boundary("NextAttribute", || unsafe {
            if fetched.is_null() && count > 1 || items.is_null() && count > 0 {
                return Err(E_POINTER.into());
            }
            if !fetched.is_null() {
                fetched.write(0);
            }
            if count == 0 {
                return Ok(());
            }
            if self.consumed.replace(true) {
                return Err(S_FALSE.into());
            }
            items.write(Some(new_attribute()));
            if !fetched.is_null() {
                fetched.write(1);
            }
            if count > 1 {
                return Err(S_FALSE.into());
            }
            Ok(())
        })
    }

    fn Reset(&self) -> Result<()> {
        boundary("ResetAttributeEnum", || {
            self.consumed.set(false);
            Ok(())
        })
    }

    fn Skip(&self, count: u32) -> Result<()> {
        boundary("SkipAttribute", || {
            if count > 0 && (self.consumed.replace(true) || count > 1) {
                return Err(S_FALSE.into());
            }
            Ok(())
        })
    }
}
