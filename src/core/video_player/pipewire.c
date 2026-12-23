// Only the headers are required at build time. Keep the library loaded for
// process lifetime, since other clients may share PipeWire's global state.
#include <dlfcn.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <pipewire/pipewire.h>
#include <spa/param/audio/format-utils.h>

#define PW_FUNCTIONS(X) \
    X(init) X(get_library_version) X(properties_new) X(stream_new_simple) X(stream_connect) \
    X(stream_dequeue_buffer) X(stream_queue_buffer) X(stream_destroy) \
    X(thread_loop_new) X(thread_loop_get_loop) X(thread_loop_start) \
    X(thread_loop_stop) X(thread_loop_destroy)

#define DECLARE(name) static __typeof__(&pw_##name) api_##name;
PW_FUNCTIONS(DECLARE)
static pthread_once_t once = PTHREAD_ONCE_INIT;
static bool available;
#if PW_CHECK_VERSION(0, 3, 49)
static bool has_requested;
#endif

static void load_pipewire(void) {
    void *lib = dlopen("libpipewire-0.3.so.0", RTLD_NOW | RTLD_LOCAL);
    if (!lib) return;
#define LOAD(name) if (!(api_##name = dlsym(lib, "pw_" #name))) return;
    PW_FUNCTIONS(LOAD)
    api_init(NULL, NULL);
#if PW_CHECK_VERSION(0, 3, 49)
    // The runtime may be older than the headers used to build the AppImage.
    unsigned major, minor, patch;
    if (sscanf(api_get_library_version(), "%u.%u.%u", &major, &minor, &patch) == 3)
        has_requested = major || minor > 3 || (minor == 3 && patch >= 49);
#endif
    available = true;
}

typedef void (*render_fn)(void *, float *, size_t);
struct output {
    struct pw_thread_loop *loop;
    struct pw_stream *stream;
    render_fn render;
    void *user;
};

static void process(void *data) {
    struct output *out = data;
    struct pw_buffer *b = api_stream_dequeue_buffer(out->stream);
    if (!b) return;

    struct spa_data *plane = &b->buffer->datas[0];
    const uint32_t stride = 2 * sizeof(float);
    uint32_t frames = plane->maxsize / stride;
#if PW_CHECK_VERSION(0, 3, 49)
    if (has_requested && b->requested)
        frames = SPA_MIN(b->requested, frames);
    else
#endif
        // Older clients have no requested size. Avoid queueing an entire
        // large allocation (often 256 ms) on every callback.
        frames = SPA_MIN(frames, 1024u);
    if (!plane->data) frames = 0;
    if (frames) out->render(out->user, plane->data, frames * 2);
    plane->chunk->offset = 0;
    plane->chunk->stride = stride;
    plane->chunk->size = frames * stride;
    b->size = frames;
    api_stream_queue_buffer(out->stream, b);
}

static const struct pw_stream_events events = {
    .version = PW_VERSION_STREAM_EVENTS,
    .process = process,
};

static void destroy(struct output *out) {
    if (out->stream) api_stream_destroy(out->stream);
    if (out->loop) api_thread_loop_destroy(out->loop);
    free(out);
}

void compresso_pw_close(struct output *out) {
    api_thread_loop_stop(out->loop);
    destroy(out);
}

struct output *compresso_pw_open(uint32_t rate, render_fn render, void *user) {
    pthread_once(&once, load_pipewire);
    if (!available) return NULL;
    struct output *out = calloc(1, sizeof(*out));
    if (!out) return NULL;
    out->render = render;
    out->user = user;
    out->loop = api_thread_loop_new("CompressO audio", NULL);
    if (!out->loop) goto fail;
    out->stream = api_stream_new_simple(api_thread_loop_get_loop(out->loop), "CompressO",
        api_properties_new(PW_KEY_MEDIA_TYPE, "Audio", PW_KEY_MEDIA_CATEGORY, "Playback",
                           PW_KEY_MEDIA_ROLE, "Movie", NULL), &events, out);
    if (!out->stream) goto fail;

    uint8_t storage[1024];
    struct spa_pod_builder builder = SPA_POD_BUILDER_INIT(storage, sizeof(storage));
    struct spa_audio_info_raw format = {
        .format = SPA_AUDIO_FORMAT_F32, .rate = rate, .channels = 2,
        .position = { SPA_AUDIO_CHANNEL_FL, SPA_AUDIO_CHANNEL_FR },
    };
    const struct spa_pod *param = spa_format_audio_raw_build(&builder, SPA_PARAM_EnumFormat, &format);
    if (!param || api_stream_connect(out->stream, PW_DIRECTION_OUTPUT, PW_ID_ANY,
            PW_STREAM_FLAG_AUTOCONNECT | PW_STREAM_FLAG_MAP_BUFFERS, &param, 1) < 0)
        goto fail;
    if (api_thread_loop_start(out->loop) < 0) goto fail;
    return out;
fail:
    destroy(out);
    return NULL;
}
