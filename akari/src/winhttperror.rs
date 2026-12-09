use std::{
    io::Error,
    ptr,
};

use crate::sys;

pub fn last_winhttp_error() -> Error {
    // capture last error early to prevent later calls from overwriting it
    let os_error = Error::last_os_error();
    
    // -------------------- get message id --------------------
    
    let message_id = os_error
        .raw_os_error()
        .unwrap_or(0)
        .cast_unsigned();
    
    // -------------------- get source --------------------
    
    let module_wide = chikuwa::win_string("winhttp.dll").unwrap();
    
    // SAFETY: `module_wide.as_ptr()` points to a null-terminated wide string valid for reads for the duration of the call
    let source = unsafe {
        
        sys::GetModuleHandleW(
            module_wide.as_ptr(),
        )
        
    };
    
    // -------------------- format message --------------------
    
    // `FORMAT_MESSAGE_FROM_SYSTEM`: use core windows system message table as fallback
    // `FORMAT_MESSAGE_IGNORE_INSERTS`: ignore insertion sequences, since `arguments` is null
    let mut flag = sys::FORMAT_MESSAGE_FROM_SYSTEM | sys::FORMAT_MESSAGE_IGNORE_INSERTS;
    
    if ! source.is_null() {
        // use message table from provided module
        flag |= sys::FORMAT_MESSAGE_FROM_HMODULE;
    }
    
    let mut buffer = [0_u16; 1024];
    
    // SAFETY:
    
    // 1. if `source` is `null`, it is valid since `FORMAT_MESSAGE_FROM_HMODULE` is not set
    // 2. if `source` is not `null`, it points to a valid module handle to `winhttp.dll` which remains loaded for the duration of the call
    // 3. `buffer.as_mut_ptr()` points to a live, properly aligned array valid for writes since `FORMAT_MESSAGE_ALLOCATE_BUFFER` is not set
    // 4. `n_size` as `buffer.len()` specifies the capacity in characters rather than bytes, preventing out-of-bounds writes
    // 5. `arguments` as `null` is valid since `FORMAT_MESSAGE_IGNORE_INSERTS` is set
    let result = unsafe {
        
        sys::FormatMessageW(
            flag,
            source,
            message_id,
            0, // default language search sequence
            buffer.as_mut_ptr(),
            u32::try_from(buffer.len()).expect("Unexpected truncation"),
            ptr::null(), // no arguments
        )
        
    };
    
    // formatting failed; return the default standard library error
    if result == 0 {
        return os_error;
    }
    
    let length = result;
    let message = String::from_utf16_lossy(&buffer[..length as usize]);
    
    Error::other(format!("{} (OS Error {})", message.trim_end(), message_id))
}
