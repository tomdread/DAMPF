/* SPDX-License-Identifier: MPL-2.0
 * Copyright (C) 2026 swtdr34mz (DAMPF), Tom Dread (WASM bridge)
 * C-side helpers so Rust never mirrors DAMPF C struct layouts manually. */
#include "dampf.h"
#include "params.h"
#include "presets.h"
#include <math.h>
#include <stdio.h>
#include <string.h>

int dpw_nparam(void) { return DP_NPARAM; }
int dpw_nglobal(void) { return DP_NGLOBAL; }
int dpw_lstride(void) { return DP_LSTRIDE; }
int dpw_npresets(void) { return DP_NPRESETS; }
int dpw_nsrc(void) { return DP_NSRC; }
int dpw_ndst(void) { return DP_NDST; }

int dpw_preset_monster(int idx)
{
    if (idx < 0 || idx >= DP_NPRESETS) return 0;
    return DP_PRESETS[idx].monster;
}

int dpw_preset_name(int idx, char *out, int cap)
{
    if (idx < 0 || idx >= DP_NPRESETS || cap <= 0) return 0;
    int n = snprintf(out, (size_t)cap, "%s", DP_PRESETS[idx].name);
    return n < 0 ? 0 : (n >= cap ? cap - 1 : n);
}

int dpw_preset_label(int idx, char *out, int cap)
{
    if (idx < 0 || idx >= DP_NPRESETS || cap <= 0) return 0;
    int n = snprintf(out, (size_t)cap, "%s (%s)", DP_PRESETS[idx].name, DP_PRESETS[idx].style);
    return n < 0 ? 0 : (n >= cap ? cap - 1 : n);
}

void dpw_load_preset(dp_t *e, int idx, int keep_perf)
{
    if (!e || idx < 0 || idx >= DP_NPRESETS) return;
    float vals[DP_NPARAM];
    dp_layer_data_t data[DP_LAYERS];
    dp_preset(idx, vals, data);
    for (int p = 0; p < DP_NPARAM; p++) {
        if (keep_perf && dp_preset_keeps(p)) continue;
        dp_param(e, p, vals[p]);
    }
    for (int l = 0; l < DP_LAYERS; l++) {
        dp_layer_data_t *dst = dp_layer_data(e, l);
        if (dst) *dst = data[l];
    }
    dp_mutate_clear(e, -1);
    dp_param(e, P_LAYER_SEL, 0.0f);
}

int dpw_format_param(const dp_t *e, int p, char *out, int cap)
{
    if (!e || p < 0 || p >= DP_NPARAM || cap <= 0) return 0;
    char name[64];
    char val[64];
    dp_param_name(p, name, (int)sizeof(name));
    dp_value_text(p, dp_get(e, p), val, (int)sizeof(val));
    int n = snprintf(out, (size_t)cap, "%s: %s", name, val);
    return n < 0 ? 0 : (n >= cap ? cap - 1 : n);
}

int dpw_format_jack(int is_out, int idx, char *out, int cap)
{
    if (cap <= 0) return 0;
    if (is_out) {
        if (idx < 0 || idx >= DP_NSRC) return 0;
        int n = snprintf(out, (size_t)cap, "%s output jack", DP_SRC_NAME[idx]);
        return n < 0 ? 0 : (n >= cap ? cap - 1 : n);
    }
    if (idx < 0 || idx >= DP_NDST) return 0;
    int n = snprintf(out, (size_t)cap, "%s input jack", DP_DST_NAME[idx]);
    return n < 0 ? 0 : (n >= cap ? cap - 1 : n);
}

int dpw_selected_layer(const dp_t *e)
{
    int l = (int)roundf(dp_get(e, P_LAYER_SEL));
    return l < 0 ? 0 : (l >= DP_LAYERS ? DP_LAYERS - 1 : l);
}

int dpw_add_cable(dp_t *e, int src, int dst)
{
    if (!e || src < 0 || src >= DP_NSRC || dst < 0 || dst >= DP_NDST) return 0;
    int l = dpw_selected_layer(e);
    dp_layer_data_t *d = dp_layer_data(e, l);
    if (!d) return 0;
    /* Replace any existing cable into the same destination jack. */
    for (int c = 0; c < DP_CABLES; c++) {
        if (d->cables[c].used && d->cables[c].dst == (uint8_t)dst) {
            d->cables[c].src = (uint8_t)src;
            return 1;
        }
    }
    for (int c = 0; c < DP_CABLES; c++) {
        if (!d->cables[c].used) {
            dp_cable_t *k = &d->cables[c];
            k->used = 1;
            k->src = (uint8_t)src;
            k->dst = (uint8_t)dst;
            k->fn = CF_THRU;
            k->amount = 1.0f;
            k->slew = 0.0f;
            k->colour = (uint8_t)((c * 3 + l) % 6);
            return 1;
        }
    }
    return 0;
}

void dpw_remove_input_cable(dp_t *e, int dst)
{
    if (!e || dst < 0 || dst >= DP_NDST) return;
    dp_layer_data_t *d = dp_layer_data(e, dpw_selected_layer(e));
    if (!d) return;
    for (int c = 0; c < DP_CABLES; c++) {
        if (d->cables[c].used && d->cables[c].dst == (uint8_t)dst) d->cables[c].used = 0;
    }
}

void dpw_clear_cables(dp_t *e)
{
    if (!e) return;
    dp_layer_data_t *d = dp_layer_data(e, dpw_selected_layer(e));
    if (!d) return;
    for (int c = 0; c < DP_CABLES; c++) d->cables[c].used = 0;
}

int dpw_get_cables(const dp_t *e, uint8_t *out, int cap)
{
    if (!e || !out || cap <= 0) return 0;
    int l = dpw_selected_layer(e);
    const dp_layer_data_t *d = dp_layer_data((dp_t *)e, l);
    if (!d) return 0;
    int m = dp_get(e, P_FRANK) > 0.5f;
    int n = 0;
    for (int c = 0; c < DP_CABLES && n < cap; c++) {
        const dp_cable_t *cb = &d->cables[c];
        if (!cb->used) continue;
        if (!m && (cb->src >= DP_SRC_CLASSIC || cb->dst >= DP_DST_CLASSIC)) continue;
        out[n * 3 + 0] = cb->src;
        out[n * 3 + 1] = cb->dst;
        out[n * 3 + 2] = cb->colour;
        n++;
    }
    return n;
}

void dpw_set_cable_props(dp_t *e, int dst, float amount, float slew, int fn)
{
    if (!e || dst < 0 || dst >= DP_NDST) return;
    dp_layer_data_t *d = dp_layer_data(e, dpw_selected_layer(e));
    if (!d) return;
    for (int c = 0; c < DP_CABLES; c++) {
        if (d->cables[c].used && d->cables[c].dst == (uint8_t)dst) {
            d->cables[c].amount = amount < -1.0f ? -1.0f : (amount > 1.0f ? 1.0f : amount);
            d->cables[c].slew = slew < 0.0f ? 0.0f : (slew > 1.0f ? 1.0f : slew);
            d->cables[c].fn = (uint8_t)(fn < 0 ? 0 : (fn >= CF_COUNT ? CF_COUNT - 1 : fn));
            return;
        }
    }
}

int dpw_get_cable_info(const dp_t *e, int dst)
{
    if (!e || dst < 0 || dst >= DP_NDST) return -1;
    const dp_layer_data_t *d = dp_layer_data((dp_t *)e, dpw_selected_layer(e));
    if (!d) return -1;
    for (int c = 0; c < DP_CABLES; c++) {
        const dp_cable_t *cb = &d->cables[c];
        if (cb->used && cb->dst == (uint8_t)dst) {
            int amt = (int)roundf((cb->amount + 1.0f) * 100.0f);
            if (amt < 0) amt = 0; if (amt > 200) amt = 200;
            int sl = (int)roundf(cb->slew * 100.0f);
            if (sl < 0) sl = 0; if (sl > 100) sl = 100;
            return (amt & 0xff) | ((sl & 0xff) << 8) | (((int)cb->fn & 0x0f) << 16) | (((int)cb->src & 0x1f) << 20);
        }
    }
    return -1;
}

void dpw_set_step_extra(dp_t *e, int layer, int step, int prob, int ratchet, int micro)
{
    if (!e || layer < 0 || layer >= DP_LAYERS || step < 0 || step >= DP_STEPS) return;
    dp_layer_data_t *d = dp_layer_data(e, layer);
    if (!d) return;
    if (prob >= 0) d->prob[step] = (uint8_t)(prob > 100 ? 100 : prob);
    if (ratchet >= 1) d->ratchet[step] = (uint8_t)(ratchet > 4 ? 4 : ratchet);
    if (micro >= -50 && micro <= 50) d->micro[step] = (int8_t)micro;
}

int dpw_get_step_extra(const dp_t *e, int layer, int step)
{
    if (!e || layer < 0 || layer >= DP_LAYERS || step < 0 || step >= DP_STEPS) return 100 | (1 << 8) | (50 << 16);
    const dp_layer_data_t *d = dp_layer_data((dp_t *)e, layer);
    if (!d) return 100 | (1 << 8) | (50 << 16);
    int prob = (int)d->prob[step];
    int ratch = (int)d->ratchet[step];
    int micro = (int)d->micro[step] + 50;
    return (prob & 0xff) | ((ratch & 0xff) << 8) | ((micro & 0xff) << 16);
}

void dpw_set_step_lock(dp_t *e, int layer, int step, int off, float norm_v)
{
    if (!e || layer < 0 || layer >= DP_LAYERS || step < 0 || step >= DP_STEPS || off < 0 || off >= DP_NVOICE) return;
    dp_layer_data_t *d = dp_layer_data(e, layer);
    if (!d) return;
    int p = P_L(layer, off);
    float lo = dp_param_min(p), hi = dp_param_max(p);
    float val = lo + (norm_v < 0.0f ? 0.0f : (norm_v > 1.0f ? 1.0f : norm_v)) * (hi - lo);
    for (int k = 0; k < DP_LOCKS; k++) {
        if (d->locks[step][k].off == (int16_t)off) { d->locks[step][k].v = val; return; }
    }
    for (int k = 0; k < DP_LOCKS; k++) {
        if (d->locks[step][k].off < 0) { d->locks[step][k].off = (int16_t)off; d->locks[step][k].v = val; return; }
    }
    /* Overwrite last slot if all 4 locks are full. */
    d->locks[step][DP_LOCKS - 1].off = (int16_t)off;
    d->locks[step][DP_LOCKS - 1].v = val;
}

void dpw_clear_step_locks(dp_t *e, int layer, int step)
{
    if (!e || layer < 0 || layer >= DP_LAYERS || step < 0 || step >= DP_STEPS) return;
    dp_layer_data_t *d = dp_layer_data(e, layer);
    if (!d) return;
    for (int k = 0; k < DP_LOCKS; k++) d->locks[step][k].off = -1;
}

int dpw_get_step_lock_count(const dp_t *e, int layer, int step)
{
    if (!e || layer < 0 || layer >= DP_LAYERS || step < 0 || step >= DP_STEPS) return 0;
    const dp_layer_data_t *d = dp_layer_data((dp_t *)e, layer);
    if (!d) return 0;
    int count = 0;
    for (int k = 0; k < DP_LOCKS; k++) if (d->locks[step][k].off >= 0) count++;
    return count;
}
