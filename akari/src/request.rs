use std::{
    io,
    ptr::{ self, NonNull },
};

use crate::{
    sys, last_winhttp_error,
    WinHttpHandle, Connection, Url, Response,
};

// INVARIANT: drop order required by the WinHTTP API (`handle` -> `connection`), do not rearrange
// struct members drop from top to bottom
pub(crate) struct Request<'s> {
    handle: WinHttpHandle,
    #[allow(dead_code)]
    connection: Connection<'s>,
}

impl<'s> Request<'s> {
    
    pub(crate) fn open(connection: Connection<'s>, url: &Url) -> io::Result<Self> {
        // -------------------- open request --------------------
        
        // enables TLS usage
        let flags = sys::WINHTTP_FLAG_SECURE;
        
        // SAFETY:
        // 1. `connection.handle.as_raw()` is a valid, open `HINTERNET` connection handle
        // 2. `url.path().as_ptr()` points to a null-terminated wide string, guaranteed by `&Url`, valid for reads for the duration of the call
        // 3. `pwsz_verb`, `pwsz_version`, `pwsz_referrer`, and `ppwsz_accept_types` as `null` is valid per the WinHTTP API
        let result = unsafe {
            
            sys::WinHttpOpenRequest(
                connection.handle.as_raw(),
                ptr::null(), // default http verb: GET
                url.path().as_ptr(), // automatically escaped by WinHTTP since `WINHTTP_FLAG_ESCAPE_DISABLE` is not set
                ptr::null(), // HTTP/1.1 by default, overridden by HTTP/2 set in `session`
                ptr::null(), // no referer
                ptr::null(), // no accept header
                flags,
            )
            
        };
        
        let handle = match NonNull::new(result) {
            // SAFETY: `result` is a uniquely owned, valid, open, synchronous request handle, and `Connection` outlives it
            Some(result) => unsafe { WinHttpHandle::from_raw(result) },
            None => return Err(last_winhttp_error()),
        };
        
        // `connection` is kept alive to prevent its `handle` getting closed
        Ok(Self { handle, connection })
    }
    
    pub(crate) fn send(self) -> io::Result<Response<'s>> {
        // -------------------- send request --------------------
        
        // SAFETY:
        // 1. `self.handle.as_raw()` is a valid, open `HINTERNET` request handle
        // 2. `lpsz_headers` as `null` with `dw_headers_length` as `0` is valid per the WinHTTP API
        // 3. `lp_optional` as `null` with `dw_optional_length` as `0` is valid per the WinHTTP API
        let result = unsafe {
            
            sys::WinHttpSendRequest(
                self.handle.as_raw(),
                ptr::null(), // no additional headers
                0, // no additional headers
                ptr::null(), // no body
                0, // no body
                0, // no body
                0, // no context
            )
            
        };
        
        if result == 0 {
            return Err(last_winhttp_error());
        }
        
        // -------------------- receive response --------------------
        
        // SAFETY:
        // 1. `self.handle.as_raw()` is a valid, open `HINTERNET` request handle
        // 2. `lp_reserved` must be `null` per the WinHTTP API
        let result = unsafe {
            
            sys::WinHttpReceiveResponse(
                self.handle.as_raw(),
                ptr::null(), // reserved
            )
            
        };
        
        if result == 0 {
            return Err(last_winhttp_error());
        }
        
        // `connection` is kept alive to prevent its `handle` getting closed
        Response::new(self.connection, self.handle)
    }
    
}
