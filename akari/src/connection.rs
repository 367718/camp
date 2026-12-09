use std::{
    io,
    ptr::NonNull,
};

use crate::{
    sys, last_winhttp_error,
    WinHttpHandle, Session, Url,
};

pub(crate) struct Connection<'s> {
    pub(crate) handle: WinHttpHandle,
    #[allow(dead_code)]
    session: &'s Session,
}

impl<'s> Connection<'s> {
    
    pub(crate) fn open(session: &'s Session, url: &Url) -> io::Result<Self> {
        // SAFETY:
        // 1. `session.handle.as_raw()` is a valid, open `HINTERNET` session handle
        // 2. `url.host().as_ptr()` points to a null-terminated wide string, guaranteed by `&Url`, valid for reads for the duration of the call
        let result = unsafe {
            
            sys::WinHttpConnect(
                session.handle.as_raw(),
                url.host().as_ptr(),
                url.port(),
                0, // reserved
            )
            
        };
        
        let handle = match NonNull::new(result) {
            // SAFETY: `result` is a uniquely owned, valid, open, synchronous connection handle, and `Session` outlives it
            Some(result) => unsafe { WinHttpHandle::from_raw(result) },
            None => return Err(last_winhttp_error()),
        };
        
        // `session` is kept alive to prevent its `handle` getting closed
        Ok(Self { handle, session })
    }
    
}
