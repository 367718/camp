use std::{
    os::raw::c_void,
    ptr::NonNull,
};

use crate::sys;

pub(crate) struct WinHttpHandle(NonNull<c_void>); // HINTERNET

impl WinHttpHandle {
    
    /// # Safety
    ///
    /// 1. `inner` is a valid, open `HINTERNET` handle whose exclusive ownership is transferred and belongs to a synchronous `Session` (no pending async operations)
    /// 2. any parent `HINTERNET` handle must outlive the `WinHttpHandle` (not be closed before `WinHttpHandle` is dropped)
    pub(crate) unsafe fn from_raw(inner: NonNull<c_void>) -> Self {
        Self(inner)
    }
    
    pub(crate) fn as_raw(&self) -> *mut c_void {
        self.0.as_ptr()
    }
    
}

impl Drop for WinHttpHandle {
    
    fn drop(&mut self) {
        // SAFETY:
        // 1. `self.0` is guaranteed to be a valid, open `HINTERNET` handle
        // 2. ownership of the raw handle belongs exclusively to this `WinHttpHandle` instance
        // 3. it is guaranteed that no operation is in progress since `WinHttpHandle` is `!Send + !Sync` and `Session` is synchronous (no `WINHTTP_FLAG_ASYNC`)
        unsafe {
            
            sys::WinHttpCloseHandle(
                self.as_raw(),
            )
            
        };
    }
    
}
