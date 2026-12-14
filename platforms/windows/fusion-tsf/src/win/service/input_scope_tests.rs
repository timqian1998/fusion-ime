use std::mem::{ManuallyDrop, size_of};
use std::path::Path;

use windows::Win32::Foundation::{E_NOTIMPL, E_OUTOFMEMORY, HWND, POINT, RECT};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemAlloc, CoUninitialize,
};
use windows::Win32::System::Variant::{VARIANT, VT_UNKNOWN};
use windows::core::BSTR;

use crate::settings::tests::Scratch;

use super::*;

struct Apartment;

impl Apartment {
    fn initialize() -> Self {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
        Self
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

struct Document {
    manager: ITfThreadMgrEx,
    document: ITfDocumentMgr,
    client: u32,
    context: ITfContext,
}

impl Document {
    fn new() -> Self {
        unsafe {
            let manager: ITfThreadMgrEx =
                CoCreateInstance(&CLSID_TF_ThreadMgr, None, CLSCTX_INPROC_SERVER).unwrap();
            let mut client = 0;
            manager
                .ActivateEx(
                    &mut client,
                    TF_TMAE_NOACTIVATETIP | TF_TMAE_NOACTIVATEKEYBOARDLAYOUT,
                )
                .unwrap();
            let document = manager.CreateDocumentMgr().unwrap();
            let mut context = None;
            let mut cookie = 0;
            document
                .CreateContext(client, 0, None::<&IUnknown>, &mut context, &mut cookie)
                .unwrap();
            let context = context.unwrap();
            document.Push(&context).unwrap();
            Self {
                manager,
                document,
                client,
                context,
            }
        }
    }

    fn runtime(&self, directory: &Path) -> Rc<Runtime> {
        let runtime = Rc::new(Runtime::default());
        runtime.connection.replace(Some(Rc::new(Connection {
            manager: self.manager.cast().unwrap(),
            keys: self.manager.cast().unwrap(),
            client: self.client,
            _threads: Subscriptions::new(self.manager.cast().unwrap()),
            display_atom: None,
            resources: Resources::load_from(
                runtime.memory.clone(),
                Some(directory.join("dict")),
                Some(directory.to_owned()),
            ),
            mouse: None,
        })));
        runtime
    }

    fn set_scope(&self, scope: InputScope) -> Subscriptions {
        let owner: ITfContextOwner = ContextOwner(scope).into();
        let mut subscriptions = Subscriptions::new(self.context.cast().unwrap());
        subscriptions.add(&owner).unwrap();
        subscriptions
    }

    fn edit(&self, edit: impl Fn(&ITfContext, u32) -> Result<()> + 'static) {
        let context = self.context.clone();
        request_edit(
            &self.context,
            self.client,
            TF_ES_SYNC | TF_ES_READWRITE,
            move |cookie| edit(&context, cookie),
        )
        .unwrap();
    }
}

impl Drop for Document {
    fn drop(&mut self) {
        unsafe {
            let _ = self.document.Pop(TF_POPF_ALL);
            let _ = self.manager.Deactivate();
        }
    }
}

#[test]
fn keyboard_disabled_and_empty_context_each_prevent_editing() {
    let _apartment = Apartment::initialize();
    let document = Document::new();
    let context = &document.context;
    let compartments: ITfCompartmentMgr = context.cast().unwrap();
    assert!(Runtime::context_is_editable(context));

    for guid in [
        GUID_COMPARTMENT_KEYBOARD_DISABLED,
        GUID_COMPARTMENT_EMPTYCONTEXT,
    ] {
        unsafe {
            compartments
                .GetCompartment(&guid)
                .unwrap()
                .SetValue(document.client, &VARIANT::from(1_i32))
                .unwrap();
        }
        assert!(!Runtime::context_is_editable(context), "{guid:?}");
        unsafe {
            compartments
                .ClearCompartment(document.client, &guid)
                .unwrap()
        };
        assert!(Runtime::context_is_editable(context));
    }
}

#[implement(ITfContextOwner, Agile = false)]
struct ContextOwner(InputScope);

impl ITfContextOwner_Impl for ContextOwner_Impl {
    fn GetACPFromPoint(&self, _: *const POINT, _: u32) -> Result<i32> {
        Err(E_NOTIMPL.into())
    }

    fn GetTextExt(&self, _: i32, _: i32, _: *mut RECT, _: *mut BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetScreenExt(&self) -> Result<RECT> {
        Err(E_NOTIMPL.into())
    }

    fn GetStatus(&self) -> Result<TS_STATUS> {
        Ok(TS_STATUS::default())
    }

    fn GetWnd(&self) -> Result<HWND> {
        Ok(HWND::default())
    }

    fn GetAttribute(&self, attribute: *const GUID) -> Result<VARIANT> {
        let mut value = VARIANT::default();
        if unsafe { *attribute } == GUID_PROP_INPUTSCOPE {
            let scope: ITfInputScope = Scope(self.0).into();
            unsafe {
                let inner = &mut *value.Anonymous.Anonymous;
                inner.vt = VT_UNKNOWN;
                inner.Anonymous.punkVal = ManuallyDrop::new(Some(scope.cast()?));
            }
        }
        Ok(value)
    }
}

#[implement(ITfInputScope, Agile = false)]
struct Scope(InputScope);

impl ITfInputScope_Impl for Scope_Impl {
    fn GetInputScopes(&self, scopes: *mut *mut InputScope, count: *mut u32) -> Result<()> {
        unsafe {
            let value = CoTaskMemAlloc(size_of::<InputScope>()).cast::<InputScope>();
            if value.is_null() {
                return Err(E_OUTOFMEMORY.into());
            }
            value.write(self.0);
            scopes.write(value);
            count.write(1);
        }
        Ok(())
    }

    fn GetPhrase(&self, _: *mut *mut BSTR, _: *mut u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetRegularExpression(&self) -> Result<BSTR> {
        Err(E_NOTIMPL.into())
    }

    fn GetSRGS(&self) -> Result<BSTR> {
        Err(E_NOTIMPL.into())
    }

    fn GetXML(&self) -> Result<BSTR> {
        Err(E_NOTIMPL.into())
    }
}

#[test]
fn private_scope_composes_and_commits_without_reading_or_learning() {
    let _apartment = Apartment::initialize();
    let document = Document::new();
    let _scope = document.set_scope(IS_PRIVATE);

    let scratch = Scratch::new();
    let mut settings = scratch.store();
    let directory = settings.ensure_file().unwrap().parent().unwrap().to_owned();
    settings.save(Edit::Scheme("xiaohe")).unwrap();
    fusion_cli::DictionaryPack::write_fixtures(&directory.join("dict")).unwrap();
    let runtime = document.runtime(&directory);
    assert!(runtime.memory.status().file_attached);
    assert!(!runtime.memory.incognito());
    let memory_path = directory.join("memory.log");
    assert!(!memory_path.exists());

    document.edit(|context, cookie| {
        let selection = composition::selection(context, cookie)?;
        let caret = composition::write(context, cookie, &selection, "前文", None, 0)?;
        let privacy = composition::privacy(context, &caret, cookie);
        assert!(
            privacy != Privacy::Normal,
            "input scope must disable context"
        );
        let selection = composition::selection(context, cookie)?;
        assert_eq!(composition::before(&selection, cookie)?, "前文");
        assert_eq!(preceding_text(privacy, None, &selection, cookie), None);
        Ok(())
    });

    for c in "nihc".chars() {
        assert!(
            runtime
                .on_key(&document.context, Key::Character(c), None)
                .unwrap()
        );
        assert!(runtime.current(&document.context).is_some());
    }
    assert_eq!(runtime.state.borrow().candidates()[0].text, "你好");
    assert!(
        runtime
            .on_key(&document.context, Key::Select(0), None)
            .unwrap()
    );
    assert!(runtime.current(&document.context).is_none());
    document.edit(|context, cookie| {
        let range = unsafe { context.GetEnd(cookie)? };
        assert_eq!(composition::before(&range, cookie)?, "前文你好");
        Ok(())
    });
    assert!(runtime.memory.learning_entries().is_empty());
    assert!(!memory_path.exists());
    assert!(runtime.mode_hint.borrow().is_none());
}

#[test]
fn protected_scope_passes_keys_to_the_host() {
    let _apartment = Apartment::initialize();
    let document = Document::new();
    let _scope = document.set_scope(IS_PASSWORD);
    let scratch = Scratch::new();
    let directory = scratch
        .store()
        .ensure_file()
        .unwrap()
        .parent()
        .unwrap()
        .to_owned();
    let runtime = document.runtime(&directory);
    let stroke = Stroke {
        physical_key: 0,
        time: mouse::now(),
        repeat: false,
    };
    let context = &document.context;
    assert!(Runtime::context_is_editable(context));
    assert!(
        !runtime
            .test_key(context, Key::TogglePunctuation { repeat: false }, stroke)
            .unwrap()
    );
    for c in "nihc".chars() {
        assert!(
            !runtime
                .on_key(context, Key::Character(c), Some(stroke))
                .unwrap()
        );
    }
    assert!(runtime.current(context).is_none());
}
