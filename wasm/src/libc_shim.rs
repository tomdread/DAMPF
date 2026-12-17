// SPDX-License-Identifier: MPL-2.0
// Allocator and minimal C math shims for wasm32-unknown-unknown builds of DAMPF.
// Note: sinf/cosf/tanf/expf/exp2f/powf/roundf/floorf/floor/fabsf/fabs are already
// provided by Rust's libm/WASM intrinsics; do NOT shadow them with recursive wrappers.

#[cfg(target_arch = "wasm32")]
mod shims {
    use std::alloc::{Layout, alloc_zeroed, dealloc};

    const HEADER: usize = 16;

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn calloc(nmemb: usize, size: usize) -> *mut u8 {
        let Some(total) = nmemb.checked_mul(size) else {
            return std::ptr::null_mut();
        };
        let Some(alloc_size) = total.checked_add(HEADER) else {
            return std::ptr::null_mut();
        };
        let Ok(layout) = Layout::from_size_align(alloc_size.max(HEADER), 16) else {
            return std::ptr::null_mut();
        };
        let raw = unsafe { alloc_zeroed(layout) };
        if raw.is_null() {
            return std::ptr::null_mut();
        }
        unsafe {
            *(raw as *mut usize) = alloc_size.max(HEADER);
            raw.add(HEADER)
        }
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn free(ptr: *mut u8) {
        if ptr.is_null() {
            return;
        }
        unsafe {
            let raw = ptr.sub(HEADER);
            let alloc_size = *(raw as *const usize);
            if let Ok(layout) = Layout::from_size_align(alloc_size, 16) {
                dealloc(raw, layout);
            }
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn fabsf(x: f32) -> f32 { x.abs() }
    #[unsafe(no_mangle)]
    pub extern "C" fn fabs(x: f64) -> f64 { x.abs() }
    #[unsafe(no_mangle)]
    pub extern "C" fn floorf(x: f32) -> f32 { x.floor() }
    #[unsafe(no_mangle)]
    pub extern "C" fn floor(x: f64) -> f64 { x.floor() }
    #[unsafe(no_mangle)]
    pub extern "C" fn roundf(x: f32) -> f32 {
        if x >= 0.0 { (x + 0.5).floor() } else { -((-x) + 0.5).floor() }
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn lroundf(x: f32) -> isize {
        roundf(x) as isize
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn fmaxf(x: f32, y: f32) -> f32 {
        if x.is_nan() { y } else if y.is_nan() { x } else if x > y { x } else { y }
    }

    // Reference std math once so compiler_builtins/libm symbols are pulled into the link.
    #[inline(never)]
    pub fn _keep_libm(x: f32) -> f32 {
        x.sin() + x.cos() + x.tan() + x.exp() + x.exp2() + x.powf(1.5)
    }
}
