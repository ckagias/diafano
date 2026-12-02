//! Hand-written bindings for the parts of `xamlOM.h` (XAML diagnostics) that Diafano uses.
//! The `windows` crate does not ship these. The method order must match the SDK header exactly.

#![allow(non_snake_case, dead_code)]

use core::ffi::c_void;
use windows::Win32::Foundation::RECT;
use windows_core::{BSTR, HRESULT, IUnknown, PCWSTR, interface};

pub type InstanceHandle = u64;

pub const MUTATION_ADD: i32 = 0;
pub const MUTATION_REMOVE: i32 = 1;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ParentChildRelation {
    pub Parent: InstanceHandle,
    pub Child: InstanceHandle,
    pub ChildIndex: u32,
}

/// The strings are BSTRs owned by the caller, so they are kept as raw pointers here.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SourceInfo {
    pub FileName: *const u16,
    pub LineNumber: u32,
    pub ColumnNumber: u32,
    pub CharPosition: u32,
    pub Hash: *const u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct VisualElement {
    pub Handle: InstanceHandle,
    pub SrcInfo: SourceInfo,
    pub Type: *const u16,
    pub Name: *const u16,
    pub NumChildren: u32,
}

/// Returned by `GetPropertyValuesChain`: owned by the receiver, so the strings are real BSTRs.
#[repr(C)]
pub struct PropertyChainSource {
    pub Handle: InstanceHandle,
    pub TargetType: BSTR,
    pub Name: BSTR,
    pub Source: i32,
    pub SrcInfo: OwnedSourceInfo,
}

#[repr(C)]
pub struct OwnedSourceInfo {
    pub FileName: BSTR,
    pub LineNumber: u32,
    pub ColumnNumber: u32,
    pub CharPosition: u32,
    pub Hash: BSTR,
}

#[repr(C)]
pub struct PropertyChainValue {
    pub Index: u32,
    pub Type: BSTR,
    pub DeclaringType: BSTR,
    pub ValueType: BSTR,
    pub ItemType: BSTR,
    pub Value: BSTR,
    pub Overridden: i32,
    pub MetadataBits: i64,
    pub PropertyName: BSTR,
    pub PropertyChainIndex: u32,
}

#[interface("AA7A8931-80E4-4FEC-8F3B-553F87B4966E")]
pub unsafe trait IVisualTreeServiceCallback: IUnknown {
    pub fn OnVisualTreeChange(
        &self,
        relation: ParentChildRelation,
        element: VisualElement,
        mutation: i32,
    ) -> HRESULT;
}

#[interface("BAD9EB88-AE77-4397-B948-5FA2DB0A19EA")]
pub unsafe trait IVisualTreeServiceCallback2: IVisualTreeServiceCallback {
    pub fn OnElementStateChanged(&self, element: InstanceHandle, state: i32, context: PCWSTR)
    -> HRESULT;
}

#[interface("A593B11A-D17F-48BB-8F66-83910731C8A5")]
pub unsafe trait IVisualTreeService: IUnknown {
    pub fn AdviseVisualTreeChange(&self, callback: *mut c_void) -> HRESULT;
    pub fn UnadviseVisualTreeChange(&self, callback: *mut c_void) -> HRESULT;
    pub fn GetEnums(&self, count: *mut u32, enums: *mut *mut c_void) -> HRESULT;
    pub fn CreateInstance(
        &self,
        type_name: *const u16,
        value: *const u16,
        instance: *mut InstanceHandle,
    ) -> HRESULT;
    pub fn GetPropertyValuesChain(
        &self,
        instance: InstanceHandle,
        source_count: *mut u32,
        sources: *mut *mut PropertyChainSource,
        property_count: *mut u32,
        values: *mut *mut PropertyChainValue,
    ) -> HRESULT;
    pub fn SetProperty(
        &self,
        instance: InstanceHandle,
        value: InstanceHandle,
        property_index: u32,
    ) -> HRESULT;
    pub fn ClearProperty(&self, instance: InstanceHandle, property_index: u32) -> HRESULT;
    pub fn GetCollectionCount(&self, instance: InstanceHandle, size: *mut u32) -> HRESULT;
    pub fn GetCollectionElements(
        &self,
        instance: InstanceHandle,
        start: u32,
        count: *mut u32,
        values: *mut *mut c_void,
    ) -> HRESULT;
    pub fn AddChild(&self, parent: InstanceHandle, child: InstanceHandle, index: u32) -> HRESULT;
    pub fn RemoveChild(&self, parent: InstanceHandle, index: u32) -> HRESULT;
    pub fn ClearChildren(&self, parent: InstanceHandle) -> HRESULT;
}

#[interface("130F5136-EC43-4F61-89C7-9801A36D2E95")]
pub unsafe trait IVisualTreeService2: IVisualTreeService {
    pub fn GetPropertyIndex(&self, object: InstanceHandle, name: PCWSTR, index: *mut u32) -> HRESULT;
    pub fn GetProperty(&self, object: InstanceHandle, index: u32, value: *mut InstanceHandle)
    -> HRESULT;
}

#[interface("18C9E2B6-3F43-4116-9F2B-FF935D7770D2")]
pub unsafe trait IXamlDiagnostics: IUnknown {
    pub fn GetDispatcher(&self, dispatcher: *mut *mut c_void) -> HRESULT;
    pub fn GetUiLayer(&self, layer: *mut *mut c_void) -> HRESULT;
    pub fn GetApplication(&self, application: *mut *mut c_void) -> HRESULT;
    pub fn GetIInspectableFromHandle(
        &self,
        instance: InstanceHandle,
        inspectable: *mut *mut c_void,
    ) -> HRESULT;
    pub fn GetHandleFromIInspectable(
        &self,
        inspectable: *mut c_void,
        instance: *mut InstanceHandle,
    ) -> HRESULT;
    pub fn HitTest(&self, rect: RECT, count: *mut u32, handles: *mut *mut InstanceHandle) -> HRESULT;
    pub fn RegisterInstance(&self, inspectable: *mut c_void, instance: *mut InstanceHandle) -> HRESULT;
    pub fn GetInitializationData(&self, data: *mut BSTR) -> HRESULT;
}

/// From `windows.ui.xaml.hosting.desktopwindowxamlsource.h`: gives the window a XAML island
/// (here, a taskbar) is drawn in.
#[interface("3cbcf1bf-2f76-4e9c-96ab-e84b37972554")]
pub unsafe trait IDesktopWindowXamlSourceNative: IUnknown {
    pub fn AttachToWindow(&self, parent: windows::Win32::Foundation::HWND) -> HRESULT;
    pub fn get_WindowHandle(&self, window: *mut windows::Win32::Foundation::HWND) -> HRESULT;
}
