/* Decode a PO-33 backup into trimmed slices. libpo is MIT; see third_party/libpo/LICENSE. */
#include "po33.h"
#include "po_stereo.h"

#include <stdlib.h>
#include <string.h>

#define KNOCK_SELECTORS 136
#define KNOCK_SLICES 136
#define KNOCK_BODY_LIMIT 2000000u

typedef struct {
    float *pcm;
    size_t frames;
} KnockSlice;

void knock_backup_free(KnockSlice *slices, size_t count);

typedef struct {
    uint8_t *data;
    size_t len;
    size_t cap;
    int open;
} RawSound;

typedef struct {
    RawSound sounds[KNOCK_SELECTORS];
    int current;
    int failed;
} Collect;

static void raw_clear(RawSound *sound) {
    free(sound->data);
    sound->data = NULL;
    sound->len = 0;
    sound->cap = 0;
    sound->open = 0;
}

static void collect_reset(Collect *collect) {
    for (int i = 0; i < KNOCK_SELECTORS; ++i)
        raw_clear(&collect->sounds[i]);
    collect->current = -1;
    collect->failed = 0;
}

static int raw_append(RawSound *sound, const uint8_t *bytes, size_t count) {
    size_t need;
    uint8_t *grown;
    if (count > KNOCK_BODY_LIMIT || sound->len > KNOCK_BODY_LIMIT - count)
        return 0;
    need = sound->len + count;
    if (need > sound->cap) {
        size_t cap = sound->cap == 0 ? 4096u : sound->cap;
        while (cap < need) {
            if (cap > KNOCK_BODY_LIMIT / 2u)
                return 0;
            cap *= 2u;
        }
        grown = (uint8_t *)realloc(sound->data, cap);
        if (!grown)
            return 0;
        sound->data = grown;
        sound->cap = cap;
    }
    memcpy(sound->data + sound->len, bytes, count);
    sound->len += count;
    return 1;
}

static int on_packet(const po32_packet_t *packet, void *user) {
    Collect *collect = (Collect *)user;
    if (packet->tag_code == PO33_TAG_SOUND_SELECT) {
        collect->current = -1;
        if (packet->payload_len == 1 && packet->payload[0] < KNOCK_SELECTORS &&
            !collect->sounds[packet->payload[0]].open) {
            collect->current = packet->payload[0];
            collect->sounds[collect->current].open = 1;
        }
        return 0;
    }
    if (packet->tag_code == PO33_TAG_SOUND_DATA && collect->current >= 0) {
        if (!raw_append(&collect->sounds[collect->current], packet->payload, packet->payload_len)) {
            collect->failed = 1;
            return 1;
        }
    }
    return 0;
}

static int emit_range(const uint8_t *body, size_t body_len, uint32_t start, uint32_t end,
                      KnockSlice *out) {
    size_t from, to, count, i;
    float *pcm;
    if (start >= body_len)
        return 1;
    from = start;
    to = end > start && (size_t)end <= body_len ? (size_t)end : body_len;
    if (to <= from)
        return 1;
    count = to - from;
    pcm = (float *)malloc(count * sizeof(float));
    if (!pcm)
        return 0;
    for (i = 0; i < count; ++i)
        pcm[i] = (float)po33_sample_decode(body[from + i]) / 32768.0f;
    out->pcm = pcm;
    out->frames = count;
    return 1;
}

static int fill_slices(Collect *collect, KnockSlice *out) {
    int selector, source_index;
    po33_sound_header_t header;
    const uint8_t *body;
    size_t body_len;
    for (selector = 0; selector < KNOCK_SELECTORS; ++selector) {
        RawSound *sound = &collect->sounds[selector];
        if (!sound->open || sound->len < 9)
            continue;
        if (po33_sound_header_decode(sound->data, 9, &header) != PO_OK)
            return 0;
        body = sound->data + 9;
        body_len = sound->len - 9;
        if (body_len == 0) {
            source_index = header.source_selector;
            if (source_index < 0 || source_index >= KNOCK_SELECTORS)
                continue;
            if (!collect->sounds[source_index].open || collect->sounds[source_index].len <= 9)
                continue;
            body = collect->sounds[source_index].data + 9;
            body_len = collect->sounds[source_index].len - 9;
        }
        if (!emit_range(body, body_len, header.range_start_raw, header.range_end_raw, &out[selector]))
            return 0;
    }
    return 1;
}

static int decode_order(const float *stereo, size_t frames, uint32_t rate,
                        po_stereo_channel_order_t order, KnockSlice *out) {
    po_stereo_workspace_t work;
    po_stereo_candidates_t candidates;
    size_t scalar_count = 0, byte_count = 0, wire_cap = 0, wire_len = 0;
    uint8_t *wire = NULL;
    Collect collect;
    int ok = 0;
    memset(&work, 0, sizeof(work));
    memset(&collect, 0, sizeof(collect));
    collect.current = -1;
    if (po_stereo_decode_requirements(frames, rate, &scalar_count, &byte_count, &wire_cap) != PO_OK)
        return 0;
    work.scalar_count = scalar_count;
    work.byte_count = byte_count;
    work.scalars = (double *)malloc(scalar_count * sizeof(double));
    work.bytes = (uint8_t *)malloc(byte_count == 0 ? 1 : byte_count);
    wire = (uint8_t *)malloc(wire_cap == 0 ? 1 : wire_cap);
    if (!work.scalars || !work.bytes || !wire)
        goto done;
    if (po_stereo_candidates_init_f32(&candidates, stereo, frames, rate, order, &work) != PO_OK)
        goto done;
    while (po_stereo_candidates_next(&candidates, wire, wire_cap, &wire_len) == PO_OK) {
        po33_decode_result_t result;
        memset(&result, 0, sizeof(result));
        collect_reset(&collect);
        if (po33_frame_parse(wire, wire_len, on_packet, &collect, &result) == PO_OK && result.done &&
            !collect.failed && fill_slices(&collect, out)) {
            ok = 1;
            break;
        }
        knock_backup_free(out, KNOCK_SLICES);
    }
done:
    collect_reset(&collect);
    free(work.scalars);
    free(work.bytes);
    free(wire);
    return ok;
}

void knock_backup_free(KnockSlice *slices, size_t count) {
    size_t i;
    if (!slices)
        return;
    for (i = 0; i < count; ++i) {
        free(slices[i].pcm);
        slices[i].pcm = NULL;
        slices[i].frames = 0;
    }
}

int knock_backup_decode(const float *stereo, size_t frames, uint32_t rate, KnockSlice *out) {
    if (!stereo || !out || frames == 0 || rate < 32000 || rate > 192000)
        return 0;
    memset(out, 0, sizeof(KnockSlice) * KNOCK_SLICES);
    if (decode_order(stereo, frames, rate, PO_STEREO_CHANNEL_NORMAL, out))
        return 1;
    knock_backup_free(out, KNOCK_SLICES);
    if (decode_order(stereo, frames, rate, PO_STEREO_CHANNEL_SWAPPED, out))
        return 1;
    knock_backup_free(out, KNOCK_SLICES);
    return 0;
}

/* A one-slot transfer should come back as audio on selector 0 only. */
int knock_backup_self_test(void) {
    enum { SAMPLES = 2000 };
    uint8_t encoded[SAMPLES];
    uint8_t *frame = NULL;
    float *audio = NULL;
    KnockSlice slices[KNOCK_SLICES];
    po_stereo_modulator_t mod;
    size_t frame_bytes = 0, allocation = 0, audio_frames = 0, written = 0;
    int i, ok = 0;
    memset(slices, 0, sizeof(slices));
    for (i = 0; i < SAMPLES; ++i)
        encoded[i] = 0x10;
    if (po33_sound_transfer_requirements(SAMPLES, &frame_bytes, &allocation) != PO_OK)
        return 0;
    frame = (uint8_t *)malloc(frame_bytes);
    if (!frame || po33_sound_transfer_build(0, encoded, SAMPLES, frame, frame_bytes, &written) != PO_OK)
        goto done;
    if (po_stereo_modulator_init(&mod, frame, written, 44100) != PO_OK)
        goto done;
    audio_frames = po_stereo_modulator_remaining(&mod);
    audio = (float *)malloc(audio_frames * 2u * sizeof(float));
    if (!audio || po_stereo_modulator_render_f32(&mod, audio, audio_frames, &written) != PO_OK)
        goto done;
    if (!knock_backup_decode(audio, written, 44100, slices))
        goto done;
    ok = slices[0].frames == SAMPLES;
    for (i = 1; i < KNOCK_SLICES; ++i)
        if (slices[i].frames != 0)
            ok = 0;
done:
    knock_backup_free(slices, KNOCK_SLICES);
    free(audio);
    free(frame);
    return ok;
}
