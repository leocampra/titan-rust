//! FFI crua para a interface C da `OpenCL::Compute`
//! (`OpenCL-SDK/lib/include/CL/Compute/compute_c.h`). Espelho fiel do header:
//! qualquer mudança lá exige a mesma mudança aqui. O uso seguro fica em
//! [`crate::device`].

#![allow(non_camel_case_types)]

use std::os::raw::{c_char, c_int, c_uint, c_ulonglong, c_void};

#[repr(C)]
pub struct clc_context_s {
    _private: [u8; 0],
}
#[repr(C)]
pub struct clc_buffer_s {
    _private: [u8; 0],
}
#[repr(C)]
pub struct clc_kernel_s {
    _private: [u8; 0],
}

pub type clc_context = *mut clc_context_s;
pub type clc_buffer = *mut clc_buffer_s;
pub type clc_kernel = *mut clc_kernel_s;

pub type clc_status = c_int;
pub const CLC_SUCCESS: clc_status = 0;
pub const CLC_ERROR_OPENCL: clc_status = 1;
pub const CLC_ERROR_INVALID_ARGUMENT: clc_status = 2;
pub const CLC_ERROR_BUILD: clc_status = 3;
pub const CLC_ERROR_NO_DEVICE: clc_status = 4;
pub const CLC_ERROR_OUT_OF_MEMORY: clc_status = 5;
pub const CLC_ERROR_UNSUPPORTED: clc_status = 6;
pub const CLC_ERROR_INTERNAL: clc_status = 7;
pub const CLC_ERROR_IO: clc_status = 8;

pub type clc_type = c_int;
pub const CLC_TYPE_I8: clc_type = 0;
pub const CLC_TYPE_U8: clc_type = 1;
pub const CLC_TYPE_I16: clc_type = 2;
pub const CLC_TYPE_U16: clc_type = 3;
pub const CLC_TYPE_I32: clc_type = 4;
pub const CLC_TYPE_U32: clc_type = 5;
pub const CLC_TYPE_I64: clc_type = 6;
pub const CLC_TYPE_U64: clc_type = 7;
pub const CLC_TYPE_F32: clc_type = 8;
pub const CLC_TYPE_F64: clc_type = 9;

pub const CLC_DEFAULT_DEVICE: usize = usize::MAX;

#[repr(C)]
pub struct clc_device_info {
    pub name: [c_char; 256],
    pub platform: [c_char; 256],
    pub is_gpu: c_int,
    pub has_fp64: c_int,
    pub global_memory: c_ulonglong,
    pub max_work_group_size: usize,
}

unsafe extern "C" {
    pub fn clc_last_error() -> *const c_char;
    pub fn clc_last_cl_error() -> c_int;

    pub fn clc_device_count(count: *mut usize) -> clc_status;
    pub fn clc_device_get_info(index: usize, info: *mut clc_device_info) -> clc_status;

    pub fn clc_context_create(index: usize, out: *mut clc_context) -> clc_status;
    pub fn clc_context_create_with_cache(
        index: usize,
        cache_dir: *const c_char,
        out: *mut clc_context,
    ) -> clc_status;
    pub fn clc_context_release(ctx: clc_context);
    pub fn clc_context_get_info(ctx: clc_context, info: *mut clc_device_info) -> clc_status;
    pub fn clc_finish(ctx: clc_context) -> clc_status;

    pub fn clc_buffer_alloc(ctx: clc_context, bytes: usize, out: *mut clc_buffer) -> clc_status;
    pub fn clc_buffer_release(buffer: clc_buffer);
    pub fn clc_buffer_size(buffer: clc_buffer) -> usize;
    pub fn clc_buffer_write(
        ctx: clc_context,
        buffer: clc_buffer,
        offset: usize,
        bytes: usize,
        src: *const c_void,
    ) -> clc_status;
    pub fn clc_buffer_read(
        ctx: clc_context,
        buffer: clc_buffer,
        offset: usize,
        bytes: usize,
        dst: *mut c_void,
    ) -> clc_status;
    pub fn clc_buffer_copy(
        ctx: clc_context,
        src: clc_buffer,
        src_offset: usize,
        dst: clc_buffer,
        dst_offset: usize,
        bytes: usize,
    ) -> clc_status;

    pub fn clc_file_size(path: *const c_char, bytes: *mut usize) -> clc_status;
    pub fn clc_file_read(
        ctx: clc_context,
        path: *const c_char,
        file_offset: usize,
        buffer: clc_buffer,
        buffer_offset: usize,
        bytes: usize,
        done: *mut usize,
    ) -> clc_status;
    pub fn clc_file_write(
        ctx: clc_context,
        path: *const c_char,
        truncate: c_int,
        file_offset: usize,
        buffer: clc_buffer,
        buffer_offset: usize,
        bytes: usize,
        done: *mut usize,
    ) -> clc_status;

    pub fn clc_fill(
        ctx: clc_context,
        out: clc_buffer,
        n: usize,
        ty: clc_type,
        value: *const c_void,
    ) -> clc_status;
    pub fn clc_sequence(
        ctx: clc_context,
        out: clc_buffer,
        n: usize,
        ty: clc_type,
        start: *const c_void,
        step: *const c_void,
    ) -> clc_status;
    pub fn clc_transform(
        ctx: clc_context,
        input: clc_buffer,
        in_type: clc_type,
        out: clc_buffer,
        out_type: clc_type,
        n: usize,
        expression: *const c_char,
    ) -> clc_status;
    pub fn clc_transform2(
        ctx: clc_context,
        in1: clc_buffer,
        type1: clc_type,
        in2: clc_buffer,
        type2: clc_type,
        out: clc_buffer,
        out_type: clc_type,
        n: usize,
        expression: *const c_char,
    ) -> clc_status;
    pub fn clc_reduce(
        ctx: clc_context,
        input: clc_buffer,
        n: usize,
        ty: clc_type,
        op: *const c_char,
        identity: *const c_char,
        init: *const c_void,
        result: *mut c_void,
    ) -> clc_status;
    pub fn clc_scan(
        ctx: clc_context,
        input: clc_buffer,
        out: clc_buffer,
        n: usize,
        ty: clc_type,
        op: *const c_char,
        identity: *const c_char,
        exclusive: c_int,
    ) -> clc_status;
    pub fn clc_sort(
        ctx: clc_context,
        keys: clc_buffer,
        key_type: clc_type,
        values: clc_buffer,
        n: usize,
        descending: c_int,
    ) -> clc_status;
    pub fn clc_copy_if(
        ctx: clc_context,
        input: clc_buffer,
        out: clc_buffer,
        n: usize,
        ty: clc_type,
        predicate: *const c_char,
        count: *mut usize,
    ) -> clc_status;

    pub fn clc_add_header(
        ctx: clc_context,
        name: *const c_char,
        content: *const c_char,
    ) -> clc_status;
    pub fn clc_kernel_create(
        ctx: clc_context,
        source: *const c_char,
        name: *const c_char,
        options: *const c_char,
        define_names: *const *const c_char,
        define_values: *const *const c_char,
        ndefines: usize,
        out: *mut clc_kernel,
    ) -> clc_status;
    pub fn clc_kernel_release(kernel: clc_kernel);
    pub fn clc_kernel_set_buffer(
        kernel: clc_kernel,
        index: c_uint,
        buffer: clc_buffer,
    ) -> clc_status;
    pub fn clc_kernel_set_value(
        kernel: clc_kernel,
        index: c_uint,
        size: usize,
        value: *const c_void,
    ) -> clc_status;
    pub fn clc_kernel_set_local(kernel: clc_kernel, index: c_uint, bytes: usize) -> clc_status;
    pub fn clc_kernel_work_group_size(
        ctx: clc_context,
        kernel: clc_kernel,
        limit: usize,
        out: *mut usize,
    ) -> clc_status;
    pub fn clc_kernel_launch(
        ctx: clc_context,
        kernel: clc_kernel,
        global: usize,
        local: usize,
    ) -> clc_status;
}
