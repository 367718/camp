use std::{
    io::{ self, Error, ErrorKind },
    mem,
    os::raw::c_void,
    ptr,
    slice,
};

use crate::{
    sys,
    Server, FormField, Response,
    ContentType, CacheControl,
};

pub struct Request<'s> {
    headers: Vec<u64>,
    body: Vec<u8>,
    answered: bool,
    server: &'s Server,
}

const REQUEST_HEADERS_SIZE_LIMIT: usize = (16 * 1024) / size_of::<u64>();
const REQUEST_BODY_SIZE_LIMIT: usize = 512 * 1024;

const REQUEST_BODY_CHUNK_CAPACITY: usize = 16 * 1024;

impl<'s> Request<'s> {
    
    // -------------------- constructors --------------------
    
    
    pub(crate) fn new(server: &'s Server) -> io::Result<Self> {
        let headers = Self::read_headers(server)?;
        let body = Self::read_body(server, &headers)?;
        let answered = false;
        
        Ok(Self { headers, body, answered, server })
    }
    
    
    // -------------------- accessors --------------------
    
    
    pub fn verb(&self) -> Option<&'static str> {
        // SAFETY: `self.headers` was allocated in `read_headers` with `REQUEST_HEADERS_SIZE_LIMIT` and populated by `HttpReceiveHttpRequest`
        let headers_data = unsafe { Self::headers_data(&self.headers) };
        
        match headers_data.verb {
            sys::HTTP_VERB_GET => Some("GET"),
            sys::HTTP_VERB_POST => Some("POST"),
            _ => None,
        }
    }
    
    pub fn path(&self) -> Option<String> {
        // SAFETY: `self.headers` was allocated in `read_headers` with `REQUEST_HEADERS_SIZE_LIMIT` and populated by `HttpReceiveHttpRequest`
        let headers_data = unsafe { Self::headers_data(&self.headers) };
        let cooked_url = &headers_data.cooked_url;
        
        if cooked_url.p_abs_path.is_null() || ! cooked_url.p_abs_path.is_aligned() || cooked_url.abs_path_length == 0 || cooked_url.abs_path_length % 2 != 0 {
            return None;
        }
        
        // SAFETY:
        // 1. `p_abs_path` was verified to be non-null and 2-byte aligned and points to a valid, contiguous sequence of `abs_path_length` bytes within `self.headers`
        // 2. `abs_path_length` was verified to be greater than `0` and an even number of bytes
        // 3. `HttpCookedUrl` length fields are byte counts that, divided by `mem::size_of::<u16>()`, match the element count expected by `slice::from_raw_parts`
        // 4. `path_utf16_slice` does not outlive `self.headers`
        let path_utf16_slice = unsafe {
            
            slice::from_raw_parts(
                cooked_url.p_abs_path,
                (cooked_url.abs_path_length as usize) / mem::size_of::<u16>(),
            )
            
        };
        
        String::from_utf16(path_utf16_slice).ok()
    }
    
    pub fn form_field<'r, 'p>(&'r self, param: &'p [u8]) -> FormField<'r, 'p> {
        // SAFETY: `self.headers` was allocated in `read_headers` with `REQUEST_HEADERS_SIZE_LIMIT` and populated by `HttpReceiveHttpRequest`
        let headers_data = unsafe { Self::headers_data(&self.headers) };
        let header_value = &headers_data.headers.known_headers[sys::HTTP_HEADER_CONTENT_TYPE];
        
        let content_type_raw_slice = if ! header_value.p_raw_value.is_null() && header_value.raw_value_length > 0 {
            
            // SAFETY:
            // 1. `p_raw_value` was verified to be non-null and `raw_value_length` to be greater than 0
            // 2. `p_raw_value` points to a valid, contiguous sequence of `raw_value_length` bytes located within `self.headers`
            // 3. `HttpKnownHeader` length fields are byte counts, which matches the `u8` element count expected by `slice::from_raw_parts`
            // 4. `content_type_raw_slice` lifetime is bound to `'r`, during which `self.headers` remains alive and immutable
            Some(unsafe {
                
                slice::from_raw_parts(
                    header_value.p_raw_value.cast::<u8>(),
                    header_value.raw_value_length as usize,
                )
                
            })
            
        } else {
            
            None
            
        };
        
        FormField::new(&self.body, content_type_raw_slice, param)
    }
    
    
    // -------------------- mutators --------------------
    
    
    pub fn start_response(&mut self, status: u16, content: ContentType, cache: CacheControl) -> io::Result<Response<'s>> {
        if self.answered {
            return Err(Error::other("Response has already been sent"));
        }
        
        self.answered = true;
        
        // SAFETY: `self.headers` was allocated in `read_headers` with `REQUEST_HEADERS_SIZE_LIMIT` and populated by `HttpReceiveHttpRequest`
        let request_id = unsafe { Self::headers_data(&self.headers) }.request_id;
        let response = Response::new(self.server, request_id, status, content, cache)?;
        
        Ok(response)
    }
    
    
    // -------------------- helpers --------------------
    
    
    fn read_headers(server: &Server) -> io::Result<Vec<u64>> {
        // `u64` is used to ensure 8-byte alignment
        let mut buffer = vec![0_u64; REQUEST_HEADERS_SIZE_LIMIT];
        let mut amount_read: u32 = 0;
        
        // SAFETY:
        // 1. `server.queue_handle()` is a valid request queue handle whose lifetime is guaranteed by the borrowed `&Server`
        // 2. `request_id` as `0` is valid and selects standard http.sys defaults
        // 3. `flags` as `0` is valid and selects standard http.sys defaults
        // 4. `buffer.as_mut_ptr().cast::<c_void>()` points to a live, non-empty, properly aligned memory buffer valid for writes
        // 5. `size_of_val(&*buffer)` matches the size in bytes of `buffer`, preventing out-of-bounds writes
        // 6. `&raw mut amount_read` points to a live, properly aligned `u32` valid for writes
        // 7. `p_overlapped` as `null` ensures synchronous execution, stack references (`amount_read`) cannot dangle
        let result = unsafe {
            
            sys::HttpReceiveHttpRequest(
                server.queue_handle(),
                0, // retrieve next available request
                0, // retrieve only request headers
                buffer.as_mut_ptr().cast::<c_void>(),
                u32::try_from(size_of_val(&*buffer)).expect("Unexpected truncation"),
                &raw mut amount_read,
                ptr::null_mut(), // synchronous call
            )
            
        };
        
        // -------------------- limit exceeded --------------------
        
        // capacity of the supplied buffer was insufficient
        if result == sys::ERROR_MORE_DATA {
            // SAFETY: `buffer` was allocated with `REQUEST_HEADERS_SIZE_LIMIT` and `request_id` is guaranteed to have been populated by `HttpReceiveHttpRequest`
            let request_id = unsafe { Self::headers_data(&buffer) }.request_id;
            Self::abort(server, request_id, 431);
            return Err(Error::new(ErrorKind::InvalidData, "Request headers exceeded maximum allowable size"));
        }
        
        // -------------------- error --------------------
        
        if result != sys::NO_ERROR {
            return Err(Error::from_raw_os_error(result.cast_signed()));
        }
        
        // -------------------- incompatible HTTP version --------------------
        
        // SAFETY: `buffer` was allocated with `REQUEST_HEADERS_SIZE_LIMIT` and populated by `HttpReceiveHttpRequest`
        let data = unsafe { Self::headers_data(&buffer) };
        
        // HTTP version requested is not supported
        if data.version != sys::HTTP_VERSION_1_1 {
            Self::abort(server, data.request_id, 505);
            return Err(Error::other("Unsupported HTTP version"));
        }
        
        Ok(buffer)
    }
    
    fn read_body(server: &Server, headers: &[u64]) -> io::Result<Vec<u8>> {
        let mut buffer = Vec::new();
        
        // SAFETY: `headers` was allocated in `read_headers` with `REQUEST_HEADERS_SIZE_LIMIT` and populated by `HttpReceiveHttpRequest`
        let headers_data = unsafe { Self::headers_data(headers) };
        
        if (headers_data.flags & sys::HTTP_REQUEST_FLAG_MORE_ENTITY_BODY_EXISTS) != 0 {
            
            let mut chunk = [0_u8; REQUEST_BODY_CHUNK_CAPACITY];
            let chunk_len = u32::try_from(chunk.len()).expect("Unexpected truncation");
            
            // `chunk` will be filled with one or more entity bodies
            let flags = sys::HTTP_RECEIVE_REQUEST_ENTITY_BODY_FLAG_FILL_BUFFER;
            
            let mut bytes_read: u32 = 0;
            
            loop {
                
                // SAFETY:
                // 1. `server.queue_handle()` is a valid request queue handle whose lifetime is guaranteed by the borrowed `&Server`
                // 2. `headers_data.request_id` is a valid request_id corresponding to a still-alive request
                // 3. `flags` is a valid option defined by the http.sys API
                // 4. `chunk.as_mut_ptr().cast::<c_void>()` points to a live, non-empty byte slice valid for writes
                // 5. `chunk_len` matches the size in bytes of `chunk`, preventing out-of-bounds writes
                // 6. `&raw mut bytes_read` points to a live, properly aligned `u32` valid for writes
                // 7. `p_overlapped` as `null` ensures synchronous execution, stack references (`chunk`, `bytes_read`) cannot dangle
                let result = unsafe {
                    
                    sys::HttpReceiveRequestEntityBody(
                        server.queue_handle(),
                        headers_data.request_id,
                        flags,
                        chunk.as_mut_ptr().cast::<c_void>(),
                        chunk_len,
                        &raw mut bytes_read,
                        ptr::null_mut(), // synchronous call
                    )
                    
                };
                
                match result {
                    
                    sys::ERROR_HANDLE_EOF => break,
                    
                    sys::NO_ERROR if bytes_read == 0 => break,
                    
                    sys::NO_ERROR => {
                        
                        if buffer.len() + (bytes_read as usize) > REQUEST_BODY_SIZE_LIMIT {
                            Self::abort(server, headers_data.request_id, 413);
                            return Err(Error::new(ErrorKind::InvalidData, "Request body exceeded maximum allowable size"));
                        }
                        
                        buffer.extend_from_slice(&chunk[..bytes_read as usize]);
                        
                    },
                    
                    _ => {
                        
                        Self::abort(server, headers_data.request_id, 500);
                        return Err(Error::from_raw_os_error(result.cast_signed()));
                        
                    },
                    
                }
                
            }
            
        }
        
        Ok(buffer)
    }
    
    fn abort(server: &Server, request_id: u64, status: u16) {
        // SAFETY: all-zero bit patterns are valid for structs that consist entirely of integer primitives and raw pointers
        let mut response: sys::HttpResponseV2 = unsafe { mem::zeroed() };
        
        response.version = sys::HTTP_VERSION_1_1;
        response.status_code = status;
        
        // `HTTP_SEND_RESPONSE_FLAG_DISCONNECT`: the network connection should be closed after sending this response
        // `HTTP_SEND_RESPONSE_FLAG_BUFFER_DATA`: enables buffering, which maximizes performance and throughput for small-to-medium responses
        let flags = sys::HTTP_SEND_RESPONSE_FLAG_DISCONNECT | sys::HTTP_SEND_RESPONSE_FLAG_BUFFER_DATA;
        let mut bytes_sent: u32 = 0;
        
        // SAFETY:
        //  1. `server.queue_handle()` is a valid request queue handle whose lifetime is guaranteed by the borrowed `&Server`
        //  2. `request_id` is a valid id obtained from `HttpReceiveHttpRequest`
        //  3. `flags` is a valid option defined by the http.sys API
        //  4. `&raw const response` points to a live, properly aligned `HttpResponseV2` with no referenced header buffers
        //  5. `p_cache_policy` as `null` is valid and selects standard http.sys defaults
        //  6. `&raw mut bytes_sent` points to a live, properly aligned `u32` valid for writes
        //  7. `p_reserved1` as `null` is required by the http.sys API
        //  8. `reserved2` as `0` is required by the http.sys API
        //  9. `p_overlapped` as `null` ensures synchronous execution, stack references (`response`, `bytes_sent`) cannot dangle
        // 10. `p_log_data` as `null` is valid and selects standard http.sys defaults
        unsafe {
            
            sys::HttpSendHttpResponse(
                server.queue_handle(),
                request_id,
                flags,
                &raw const response,
                ptr::null(), // no kernel caching
                &raw mut bytes_sent,
                ptr::null(), // reserved
                0, // reserved
                ptr::null_mut(), // synchronous call
                ptr::null(), // no logging
            )
            
        };
    }
    
    /// # Safety
    ///
    /// 1. `size_of_val(buffer)` must be greater than or equal to `size_of::<sys::HttpRequestV2>()`
    /// 2. `buffer` holds `HttpRequestV2` data populated by `HttpReceiveHttpRequest`
    unsafe fn headers_data(buffer: &[u64]) -> &sys::HttpRequestV2 {
        // SAFETY:
        // 1. `buffer.as_ptr()` is non-null and aligned to 8 bytes (`u64`), which matches the 8-byte alignment required by `HttpRequestV2`
        // 2. `size_of_val(buffer) >= size_of::<sys::HttpRequestV2>()` is guaranteed by the caller
        // 3. all bytes in `&[u64]` are initialized and valid for integer primitives and raw pointers
        // 4. `&HttpRequestV2` lifetime is tied to `buffer`
        unsafe { &*buffer.as_ptr().cast::<sys::HttpRequestV2>() }
    }
    
}

impl Drop for Request<'_> {
    
    fn drop(&mut self) {
        
        // unaswered request; assume error and close connection
        if ! self.answered {
            
            // SAFETY: `self.headers` was allocated in `read_headers` with `REQUEST_HEADERS_SIZE_LIMIT` and populated by `HttpReceiveHttpRequest`
            let request_id = unsafe { Self::headers_data(&self.headers) }.request_id;
            Self::abort(self.server, request_id, 500);
            
        }
        
    }
    
}
