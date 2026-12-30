/* Deterministically exercise the software sink's cancellation ordering
 * with a minimal local GstBaseSink. No WebKit internals are linked here. */
#include "../../apps/desktop/native/tangmedia.c"
#include <stdio.h>

typedef struct { GstBaseSink parent; } WebKitVideoSink;
typedef struct { GstBaseSinkClass parent; } WebKitVideoSinkClass;
G_DEFINE_TYPE(WebKitVideoSink, webkit_video_sink, GST_TYPE_BASE_SINK)

static guint cancelled;
static void webkit_video_sink_init(WebKitVideoSink *sink) { (void)sink; }
static void webkit_video_sink_class_init(WebKitVideoSinkClass *klass) {
    static GstStaticPadTemplate input=GST_STATIC_PAD_TEMPLATE("sink",GST_PAD_SINK,GST_PAD_ALWAYS,GST_STATIC_CAPS_ANY);
    gst_element_class_add_static_pad_template(GST_ELEMENT_CLASS(klass),&input);
    cancelled=g_signal_new("repaint-cancelled",G_TYPE_FROM_CLASS(klass),G_SIGNAL_RUN_LAST,
        0,NULL,NULL,NULL,G_TYPE_NONE,0);
}

typedef struct {
    GstBaseSink *sink;
    GMutex mutex;
    GCond changed;
    guint ignore,signals;
    gboolean entered,notified,timed_out;
} Render;

static gpointer draw(gpointer data) {
    Render *r=data;
    GST_BASE_SINK_PREROLL_LOCK(r->sink);
    g_mutex_lock(&r->mutex);
    r->entered=TRUE;
    g_cond_signal(&r->changed);
    gint64 end=g_get_monotonic_time()+G_TIME_SPAN_SECOND;
    while(!r->notified){
        if(!g_cond_wait_until(&r->changed,&r->mutex,end)){
            r->timed_out=TRUE;
            break;
        }
    }
    g_mutex_unlock(&r->mutex);
    GST_BASE_SINK_PREROLL_UNLOCK(r->sink);
    return NULL;
}

static void cancel(GstBaseSink *sink,Render *r) {
    g_assert(sink==r->sink);
    g_mutex_lock(&r->mutex);
    if(++r->signals>r->ignore){
        r->notified=TRUE;
        g_cond_signal(&r->changed);
    }
    g_mutex_unlock(&r->mutex);
}

static void run(guint ignore,gboolean busy) {
    Render r={.ignore=ignore};
    g_mutex_init(&r.mutex);
    g_cond_init(&r.changed);
    r.sink=g_object_new(webkit_video_sink_get_type(),NULL);
    g_signal_connect(r.sink,"repaint-cancelled",G_CALLBACK(cancel),&r);
    guard_repaint(GST_ELEMENT(r.sink));
    guard_repaint(GST_ELEMENT(r.sink));
    GThread *thread=NULL;
    if(busy){
        g_mutex_lock(&r.mutex);
        thread=g_thread_new("render",draw,&r);
        while(!r.entered)g_cond_wait(&r.changed,&r.mutex);
        g_mutex_unlock(&r.mutex);
    }
    g_signal_emit(r.sink,cancelled,0);
    if(thread)g_thread_join(thread);
    g_assert_false(r.timed_out);
    if(busy)g_assert_true(r.notified);
    else g_assert_cmpuint(r.signals,==,1);
    g_assert_true(GST_BASE_SINK_PREROLL_TRYLOCK(r.sink));
    GST_BASE_SINK_PREROLL_UNLOCK(r.sink);
    gst_object_unref(r.sink);
    g_cond_clear(&r.changed);
    g_mutex_clear(&r.mutex);
}
int main(void) {
    gst_init(NULL,NULL);
    run(0,FALSE);
    for(guint i=0;i<10;i++){
        run(0,TRUE);
        run(1,TRUE);
        run(4,TRUE);
    }
    printf("{\"idle\":1,\"busy\":30,\"late\":20,\"timeouts\":0}\n");
    return 0;
}
