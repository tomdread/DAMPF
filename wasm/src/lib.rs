// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 swtdr34mz (DAMPF), Tom Dread (WASM bridge)
//
// WebAssembly bridge for DAMPF's C DSP engine, matching the AudioWorklet ABI
// used by synths.artomos.org (worklet.js).

mod libc_shim;

use std::ffi::c_void;

#[repr(C)]
struct DpEngine {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn dp_new(sample_rate: f32) -> *mut DpEngine;
    fn dp_free(e: *mut DpEngine);
    fn dp_param(e: *mut DpEngine, p: i32, v: f32);
    fn dp_get(e: *const DpEngine, p: i32) -> f32;
    fn dp_param_min(p: i32) -> f32;
    fn dp_param_max(p: i32) -> f32;
    fn dp_transport(e: *mut DpEngine, bpm: f32, ppq: f64, playing: i32);
    fn dp_run(e: *mut DpEngine, on: i32);
    fn dp_running(e: *const DpEngine) -> i32;
    fn dp_bpm(e: *const DpEngine) -> f32;
    fn dp_advance(e: *mut DpEngine, layer: i32);
    fn dp_trigger(e: *mut DpEngine, layer: i32, velocity: f32);
    fn dp_note(e: *mut DpEngine, note: i32, velocity: f32);
    fn dp_cc(e: *mut DpEngine, cc: i32, v: f32);
    fn dp_mutate_clear(e: *mut DpEngine, layer: i32);
    fn dp_store_b(e: *mut DpEngine, layer: i32);
    fn dp_step(e: *const DpEngine, layer: i32) -> i32;
    fn dp_hits(e: *const DpEngine, layer: i32) -> u32;
    fn dp_level(e: *const DpEngine, layer: i32) -> f32;
    fn dp_awake(e: *const DpEngine) -> f32;
    fn dp_host_clock(e: *mut DpEngine, has: i32);
    fn dp_render(
        e: *mut DpEngine,
        ext: *const f32,
        main_l: *mut f32,
        main_r: *mut f32,
        aux_l: *const *mut f32,
        aux_r: *const *mut f32,
        n: i32,
    );

    fn dpw_nparam() -> i32;
    fn dpw_npresets() -> i32;
    fn dpw_preset_monster(idx: i32) -> i32;
    fn dpw_preset_name(idx: i32, out: *mut u8, cap: i32) -> i32;
    fn dpw_preset_label(idx: i32, out: *mut u8, cap: i32) -> i32;
    fn dpw_load_preset(e: *mut DpEngine, idx: i32, keep_perf: i32);
    fn dpw_format_param(e: *const DpEngine, p: i32, out: *mut u8, cap: i32) -> i32;
    fn dpw_format_jack(is_out: i32, idx: i32, out: *mut u8, cap: i32) -> i32;
    fn dpw_selected_layer(e: *const DpEngine) -> i32;
    fn dpw_add_cable(e: *mut DpEngine, src: i32, dst: i32) -> i32;
    fn dpw_remove_input_cable(e: *mut DpEngine, dst: i32);
    fn dpw_clear_cables(e: *mut DpEngine);
    fn dpw_get_cables(e: *const DpEngine, out: *mut u8, cap: i32) -> i32;
    fn dpw_set_cable_props(e: *mut DpEngine, dst: i32, amount: f32, slew: f32, func: i32);
    fn dpw_get_cable_info(e: *const DpEngine, dst: i32) -> i32;
    fn dpw_set_step_extra(e: *mut DpEngine, layer: i32, step: i32, prob: i32, ratchet: i32, micro: i32);
    fn dpw_get_step_extra(e: *const DpEngine, layer: i32, step: i32) -> i32;
    fn dpw_set_step_lock(e: *mut DpEngine, layer: i32, step: i32, off: i32, norm_v: f32);
    fn dpw_clear_step_locks(e: *mut DpEngine, layer: i32, step: i32);
    fn dpw_get_step_lock_count(e: *const DpEngine, layer: i32, step: i32) -> i32;
}

const P_FRANK: i32 = 0;
const P_BOLT: i32 = 1;
const P_TEMPO: i32 = 2;
const P_SEQ_MODE: i32 = 3;
const P_VOLUME: i32 = 5;

#[repr(C)]
pub struct DampfWasm {
    dp: *mut DpEngine,
    sr: f32,
    training: bool,
    pending_announce: bool,
    announce_buf: [u8; 256],
    announce_len: usize,
    shift_last_sample: u64,
    sample_clock: u64,
    preset_idx: u8,
    own_running: bool,
    midi_clock_running: bool,
    midi_clock_ppq: f64,
    midi_clock_bpm: f32,
    midi_clock_last_sample: u64,
    midi_clock_has_last: bool,
}

impl DampfWasm {
    fn queue_text(&mut self, bytes: &[u8]) {
        let len = bytes.len().min(self.announce_buf.len() - 1);
        self.announce_buf[..len].copy_from_slice(&bytes[..len]);
        self.announce_buf[len] = 0;
        self.announce_len = len;
        self.pending_announce = true;
    }

    fn announce_param(&mut self, p: i32) {
        let mut tmp = [0u8; 256];
        let n = unsafe { dpw_format_param(self.dp, p, tmp.as_mut_ptr(), tmp.len() as i32) };
        if n > 0 {
            self.queue_text(&tmp[..n as usize]);
        }
    }

    fn norm_to_raw(p: i32, norm: f32) -> f32 {
        let lo = unsafe { dp_param_min(p) };
        let hi = unsafe { dp_param_max(p) };
        let v = norm.clamp(0.0, 1.0);
        lo + v * (hi - lo)
    }

    fn raw_to_norm(p: i32, raw: f32) -> f32 {
        let lo = unsafe { dp_param_min(p) };
        let hi = unsafe { dp_param_max(p) };
        let span = hi - lo;
        if span.abs() < 1e-9 {
            0.0
        } else {
            ((raw - lo) / span).clamp(0.0, 1.0)
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dampf_new(sample_rate: f32) -> *mut DampfWasm {
    let sr = if sample_rate > 1000.0 { sample_rate } else { 44100.0 };
    let dp = unsafe { dp_new(sr) };
    if dp.is_null() {
        return std::ptr::null_mut();
    }
    unsafe {
        dp_host_clock(dp, 0);
        // Start on preset 0 (DAMPFHAMMER) so pressing Run/Stop immediately plays a punchy groove.
        dpw_load_preset(dp, 0, 0);
        // Set default tempo to ~124 BPM and comfortable output volume.
        dp_param(dp, P_TEMPO, (124.0 - 30.0) / 270.0);
        dp_param(dp, P_VOLUME, 0.78);
    }
    let state = Box::new(DampfWasm {
        dp,
        sr,
        training: false,
        pending_announce: false,
        announce_buf: [0u8; 256],
        announce_len: 0,
        shift_last_sample: 0,
        sample_clock: 0,
        preset_idx: 0,
        own_running: false,
        midi_clock_running: false,
        midi_clock_ppq: 0.0,
        midi_clock_bpm: 124.0,
        midi_clock_last_sample: 0,
        midi_clock_has_last: false,
    });
    Box::into_raw(state)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_free(eng: *mut DampfWasm) {
    if eng.is_null() {
        return;
    }
    unsafe {
        let state = Box::from_raw(eng);
        dp_free(state.dp);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_param_count(_eng: *const DampfWasm) -> i32 {
    unsafe { dpw_nparam() }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_set_param(eng: *mut DampfWasm, p: i32, norm: f32, user: i32) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    if s.training && user != 0 {
        s.announce_param(p);
        return;
    }
    let raw = DampfWasm::norm_to_raw(p, norm);
    unsafe { dp_param(s.dp, p, raw) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_get_param(eng: *const DampfWasm, p: i32) -> f32 {
    if eng.is_null() {
        return 0.0;
    }
    let s = unsafe { &*eng };
    let raw = unsafe { dp_get(s.dp, p) };
    DampfWasm::raw_to_norm(p, raw)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_format_param(
    eng: *const DampfWasm,
    p: i32,
    buf: *mut u8,
    cap: i32,
) -> i32 {
    if eng.is_null() || buf.is_null() || cap <= 0 {
        return 0;
    }
    let s = unsafe { &*eng };
    unsafe { dpw_format_param(s.dp, p, buf, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_touch_param(eng: *mut DampfWasm, p: i32) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    if s.training {
        s.announce_param(p);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_touch_jack(eng: *mut DampfWasm, is_out: i32, idx: i32) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    if !s.training {
        return;
    }
    let mut tmp = [0u8; 128];
    let n = unsafe { dpw_format_jack(is_out, idx, tmp.as_mut_ptr(), tmp.len() as i32) };
    if n > 0 {
        s.queue_text(&tmp[..n as usize]);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_set_training(eng: *mut DampfWasm, on: i32) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    s.training = on != 0;
    s.queue_text(if s.training { b"Training Mode on" } else { b"Training Mode off" });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_shift(eng: *mut DampfWasm, down: i32) {
    if eng.is_null() || down == 0 {
        return;
    }
    let s = unsafe { &mut *eng };
    let window = (s.sr * 0.45) as u64;
    if s.shift_last_sample > 0 && s.sample_clock.saturating_sub(s.shift_last_sample) <= window {
        s.shift_last_sample = 0;
        s.training = !s.training;
        s.queue_text(if s.training { b"Training Mode on" } else { b"Training Mode off" });
    } else {
        s.shift_last_sample = s.sample_clock.max(1);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_sysex(
    eng: *const DampfWasm,
    _a: i32,
    _b: i32,
    _c: i32,
) -> i32 {
    if eng.is_null() {
        return -1;
    }
    let s = unsafe { &*eng };
    if s.pending_announce { 0 } else { -1 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_announcement(
    eng: *mut DampfWasm,
    buf: *mut u8,
    cap: i32,
) -> i32 {
    if eng.is_null() || buf.is_null() || cap <= 0 {
        return 0;
    }
    let s = unsafe { &mut *eng };
    s.pending_announce = false;
    let n = s.announce_len.min((cap - 1) as usize);
    unsafe {
        std::ptr::copy_nonoverlapping(s.announce_buf.as_ptr(), buf, n);
        *buf.add(n) = 0;
    }
    n as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_button(eng: *mut DampfWasm, btn: i32) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    if s.training {
        let msg: &[u8] = match btn {
            0 => b"Trigger: fires the current step immediately",
            1 => b"Run / Stop: starts or stops the internal step sequencer",
            2 => b"Advance: steps forward one step and plays it",
            3 => b"Store B: snapshots current step pitches and velocities as Morph B",
            4 => b"Clear Mutate: resets pitch mutation drift back to zero",
            5 | 6 => b"Bolt: hold for instant FM burst, ratchets, filter scream and pitch chaos",
            _ => b"Panel button",
        };
        s.queue_text(msg);
        return;
    }
    unsafe {
        match btn {
            0 => dp_trigger(s.dp, -1, -1.0),
            1 => {
                s.own_running = !s.own_running;
                dp_run(s.dp, if s.own_running { 1 } else { 0 });
                dp_transport(
                    s.dp,
                    s.midi_clock_bpm,
                    s.midi_clock_ppq,
                    if s.midi_clock_running { 1 } else { 0 },
                );
            }
            2 => dp_advance(s.dp, -1),
            3 => {
                dp_store_b(s.dp, -1);
                s.queue_text(b"Morph B stored");
            }
            4 => {
                dp_mutate_clear(s.dp, -1);
                s.queue_text(b"Pitch mutation cleared");
            }
            5 => dp_param(s.dp, P_BOLT, 1.0),
            6 => dp_param(s.dp, P_BOLT, 0.0),
            _ => {}
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_preset_count(_eng: *const DampfWasm) -> i32 {
    unsafe { dpw_npresets() }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_preset_monster(_eng: *const DampfWasm, idx: i32) -> i32 {
    unsafe { dpw_preset_monster(idx) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_preset_name(
    _eng: *const DampfWasm,
    idx: i32,
    buf: *mut u8,
    cap: i32,
) -> i32 {
    unsafe { dpw_preset_name(idx, buf, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_preset_label(
    _eng: *const DampfWasm,
    idx: i32,
    buf: *mut u8,
    cap: i32,
) -> i32 {
    unsafe { dpw_preset_label(idx, buf, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_load_preset(eng: *mut DampfWasm, idx: i32) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    let count = unsafe { dpw_npresets() };
    if idx < 0 || idx >= count {
        return;
    }
    unsafe { dpw_load_preset(s.dp, idx, 1) };
    s.preset_idx = idx as u8;
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_add_cable(eng: *mut DampfWasm, src: i32, dst: i32) -> i32 {
    if eng.is_null() {
        return 0;
    }
    let s = unsafe { &mut *eng };
    unsafe { dpw_add_cable(s.dp, src, dst) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_remove_input_cable(eng: *mut DampfWasm, dst: i32) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    unsafe { dpw_remove_input_cable(s.dp, dst) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_clear_cables(eng: *mut DampfWasm) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    unsafe { dpw_clear_cables(s.dp) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_get_cables(eng: *const DampfWasm, buf: *mut u8, cap: i32) -> i32 {
    if eng.is_null() || buf.is_null() || cap <= 0 {
        return 0;
    }
    let s = unsafe { &*eng };
    unsafe { dpw_get_cables(s.dp, buf, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_set_cable_props(
    eng: *mut DampfWasm,
    dst: i32,
    amount: f32,
    slew: f32,
    func: i32,
) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    unsafe { dpw_set_cable_props(s.dp, dst, amount, slew, func) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_get_cable_info(eng: *const DampfWasm, dst: i32) -> i32 {
    if eng.is_null() {
        return -1;
    }
    let s = unsafe { &*eng };
    unsafe { dpw_get_cable_info(s.dp, dst) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_set_step_extra(
    eng: *mut DampfWasm,
    layer: i32,
    step: i32,
    prob: i32,
    ratchet: i32,
    micro: i32,
) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    unsafe { dpw_set_step_extra(s.dp, layer, step, prob, ratchet, micro) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_get_step_extra(eng: *const DampfWasm, layer: i32, step: i32) -> i32 {
    if eng.is_null() {
        return 100 | (1 << 8) | (50 << 16);
    }
    let s = unsafe { &*eng };
    unsafe { dpw_get_step_extra(s.dp, layer, step) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_set_step_lock(
    eng: *mut DampfWasm,
    layer: i32,
    step: i32,
    off: i32,
    norm_v: f32,
) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    unsafe { dpw_set_step_lock(s.dp, layer, step, off, norm_v) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_clear_step_locks(eng: *mut DampfWasm, layer: i32, step: i32) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    unsafe { dpw_clear_step_locks(s.dp, layer, step) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_get_step_lock_count(
    eng: *const DampfWasm,
    layer: i32,
    step: i32,
) -> i32 {
    if eng.is_null() {
        return 0;
    }
    let s = unsafe { &*eng };
    unsafe { dpw_get_step_lock_count(s.dp, layer, step) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_process(
    eng: *mut DampfWasm,
    out_l: *mut f32,
    out_r: *mut f32,
    frames: i32,
    midi_ptr: *const u8,
    midi_count: i32,
    _midi_out_ptr: *mut u8,
    _midi_out_cap: i32,
) -> i32 {
    if eng.is_null() || out_l.is_null() || out_r.is_null() || frames <= 0 {
        return 0;
    }
    let s = unsafe { &mut *eng };

    if !midi_ptr.is_null() && midi_count > 0 {
        for i in 0..midi_count as usize {
            let base = unsafe { midi_ptr.add(i * 8) };
            let ev_frame = unsafe {
                i32::from_le_bytes([*base, *base.add(1), *base.add(2), *base.add(3)])
            }
            .max(0) as u64;
            let len = unsafe { *base.add(4) };
            if len == 0 {
                continue;
            }
            let b0 = unsafe { *base.add(5) };
            let b1 = unsafe { *base.add(6) };
            let b2 = unsafe { *base.add(7) };
            match b0 {
                0xFA => {
                    // MIDI Start: sync to browser Transport clock.
                    s.midi_clock_running = true;
                    s.midi_clock_ppq = 0.0;
                    s.midi_clock_has_last = false;
                }
                0xFC => {
                    // MIDI Stop
                    s.midi_clock_running = false;
                    s.midi_clock_has_last = false;
                }
                0xF8 => {
                    // MIDI Clock (24 PPQN)
                    let at = s.sample_clock + ev_frame;
                    if s.midi_clock_has_last && at > s.midi_clock_last_sample {
                        let dt = (at - s.midi_clock_last_sample) as f32 / s.sr;
                        if dt > 0.001 && dt < 1.0 {
                            let est = 60.0 / (dt * 24.0);
                            if (20.0..=320.0).contains(&est) {
                                s.midi_clock_bpm = s.midi_clock_bpm * 0.8 + est * 0.2;
                            }
                        }
                    }
                    s.midi_clock_last_sample = at;
                    s.midi_clock_has_last = true;
                    if s.midi_clock_running {
                        s.midi_clock_ppq += 1.0 / 24.0;
                    }
                }
                _ => {
                    let status = b0 & 0xF0;
                    if status == 0x90 && b2 > 0 {
                        unsafe { dp_note(s.dp, b1 as i32, (b2 as f32) / 127.0) };
                    } else if status == 0xB0 {
                        unsafe { dp_cc(s.dp, b1 as i32, (b2 as f32) / 127.0) };
                        if b1 == 120 || b1 == 123 {
                            s.own_running = false;
                            s.midi_clock_running = false;
                            unsafe { dp_run(s.dp, 0) };
                        }
                    }
                }
            }
        }
    }

    unsafe {
        dp_transport(
            s.dp,
            s.midi_clock_bpm,
            s.midi_clock_ppq,
            if s.midi_clock_running { 1 } else { 0 },
        );
        dp_render(
            s.dp,
            std::ptr::null(),
            out_l,
            out_r,
            std::ptr::null(),
            std::ptr::null(),
            frames,
        );
    }
    s.sample_clock = s.sample_clock.wrapping_add(frames as u64);
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dampf_status(eng: *const DampfWasm, out: *mut u8) {
    if eng.is_null() || out.is_null() {
        return;
    }
    let s = unsafe { &*eng };
    let buf = unsafe { std::slice::from_raw_parts_mut(out, 40) };
    buf.fill(0);
    unsafe {
        buf[0] = dp_running(s.dp) as u8;
        buf[1] = dpw_selected_layer(s.dp) as u8;
        buf[2] = if dp_get(s.dp, P_FRANK) > 0.5 { 1 } else { 0 };
        buf[3] = if s.training { 1 } else { 0 };
        for l in 0..4 {
            let st = dp_step(s.dp, l as i32);
            buf[4 + l] = if st < 0 { 255 } else { st as u8 };
            buf[8 + l] = (dp_hits(s.dp, l as i32) & 0xff) as u8;
        }
        buf[12] = s.preset_idx;
        buf[13] = if dp_get(s.dp, P_BOLT) > 0.5 { 1 } else { 0 };
        buf[14] = dp_get(s.dp, P_SEQ_MODE).round() as u8;
        buf[15] = 0;
        for l in 0..4 {
            let lvl = dp_level(s.dp, l as i32);
            buf[16 + l * 4..20 + l * 4].copy_from_slice(&lvl.to_le_bytes());
        }
        buf[32..36].copy_from_slice(&dp_awake(s.dp).to_le_bytes());
        buf[36..40].copy_from_slice(&dp_bpm(s.dp).to_le_bytes());
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn web_alloc(len: usize) -> *mut u8 {
    let mut buf = vec![0u8; len.max(1)].into_boxed_slice();
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len.max(1))) });
    }
}

// Keep unused import warning silent if needed.
const _: *const c_void = std::ptr::null();
