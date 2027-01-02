/* SPDX-License-Identifier: LGPL-2.1-or-later
 * Local source for WebKitGTK. No paths, redirects, or network requests.
 * Unix SCM_RIGHTS grants the player one open read-only descriptor.
 */
#define _GNU_SOURCE
#define PACKAGE "tang-video"
#include <gst/gst.h>
#include <gst/base/gstbasesrc.h>
#include <gst/base/gstbasesink.h>
#include <errno.h>
#include <sys/un.h>
#include <sys/stat.h>
#include <sys/socket.h>
#include <unistd.h>
#include <fcntl.h>
#include <string.h>

typedef struct {
    GstBaseSrc parent;
    gchar *uri;
    gint fd;
    guint64 size;
} TangMedia;
typedef struct { GstBaseSrcClass parent; } TangMediaClass;
static void uri_init(gpointer iface, gpointer data);
G_DEFINE_TYPE_WITH_CODE(TangMedia, tang_media, GST_TYPE_BASE_SRC,
                        G_IMPLEMENT_INTERFACE(GST_TYPE_URI_HANDLER, uri_init))
#define PREFIX "tangmedia://localhost/"
static gboolean valid_id(const gchar *id) {
    return id && strlen(id)==32 && strspn(id,"0123456789abcdef")==32;
}
static gboolean valid_uri(const gchar *uri) {
    if (!uri || !g_str_has_prefix(uri,PREFIX) || strlen(uri)>110) return FALSE;
    gchar **v=g_strsplit(uri+strlen(PREFIX),"/",4);
    gboolean valid=g_strv_length(v)==3 && valid_id(v[0]) && valid_id(v[2]) &&
        (!strcmp(v[1],"file") || !strcmp(v[1],"proxy"));
    g_strfreev(v);
    return valid;
}
static gint obtain(const gchar *uri) {
    const gchar *name=g_getenv("TANG_MEDIA_SOCKET");
    struct sockaddr_un addr={.sun_family=AF_UNIX};
    if (!valid_uri(uri) || !name || *name!='/' || strlen(name)>=sizeof(addr.sun_path)) return -1;
    memcpy(addr.sun_path,name,strlen(name)+1);
    int sock=socket(AF_UNIX,SOCK_STREAM|SOCK_CLOEXEC,0);
    if (sock<0) return -1;
    int fd=-1;
    struct timeval tv={.tv_sec=10};
    setsockopt(sock,SOL_SOCKET,SO_RCVTIMEO,&tv,sizeof(tv));
    setsockopt(sock,SOL_SOCKET,SO_SNDTIMEO,&tv,sizeof(tv));
    if (connect(sock,(struct sockaddr *)&addr,sizeof(addr))<0) goto done;
    struct ucred cred;
    socklen_t n=sizeof(cred);
    if (getsockopt(sock,SOL_SOCKET,SO_PEERCRED,&cred,&n)<0 || cred.uid!=geteuid()) goto done;
    gchar bytes[128];
    int len=g_snprintf(bytes,sizeof(bytes),"%s\n",uri+strlen(PREFIX));
    if (send(sock,bytes,len,MSG_NOSIGNAL)!=len) goto done;
    char c=0;
    struct iovec io={.iov_base=&c,.iov_len=1};
    union { struct cmsghdr aligned; char raw[CMSG_SPACE(sizeof(int))]; } control={0};
    struct msghdr msg={.msg_iov=&io,.msg_iovlen=1,.msg_control=control.raw,.msg_controllen=sizeof(control.raw)};
    if (recvmsg(sock,&msg,MSG_CMSG_CLOEXEC)!=1) goto done;
    struct cmsghdr *header=CMSG_FIRSTHDR(&msg);
    if (header && header->cmsg_type==SCM_RIGHTS && header->cmsg_level==SOL_SOCKET &&
        header->cmsg_len==CMSG_LEN(sizeof(int))) {
        memcpy(&fd,CMSG_DATA(header),sizeof(int));
        if(c!='+' || (fcntl(fd,F_GETFL)&O_ACCMODE)!=O_RDONLY) {
            close(fd);
            fd=-1;
        }
    }
done:
    close(sock);
    return fd;
}
/* In WebKitGTK's software video sink, a frame can enter its repaint wait
 * just after unlock() cancels the repaint. The UI is then waiting for the
 * very same rendering thread to release the GStreamer preroll lock.
 *
 * Only while WebKit is already cancelling, repeat the cancellation if the
 * render lock is still busy. Stay in the original signal's lifetime: never
 * enqueue callbacks that could outlive the player. Never emit under lock. */
static void finish_repaint(GstBaseSink *sink,gpointer signal_id) {
    static _Thread_local gboolean repeating;
    if(repeating)return;
    gint64 deadline=g_get_monotonic_time()+100*G_TIME_SPAN_MILLISECOND;
    for(gulong delay=0;;delay=MIN(delay*2+200,3000UL)){
        if(delay)g_usleep(delay);
        if(GST_BASE_SINK_PREROLL_TRYLOCK(sink)){
            GST_BASE_SINK_PREROLL_UNLOCK(sink);
            return;
        }
        if(delay){
            repeating=TRUE;
            g_signal_emit(sink,GPOINTER_TO_UINT(signal_id),0);
            repeating=FALSE;
        }
        if(g_get_monotonic_time()>=deadline)return;
    }
}
static void guard_repaint(GstElement *sink) {
    if(!GST_IS_BASE_SINK(sink)||strcmp(G_OBJECT_TYPE_NAME(sink),"WebKitVideoSink")||
       g_object_get_data(G_OBJECT(sink),"tang-repaint-guard"))return;
    guint id=g_signal_lookup("repaint-cancelled",G_OBJECT_TYPE(sink));
    if(!id)return;
    GSignalQuery signal={0};
    g_signal_query(id,&signal);
    if(signal.n_params||signal.return_type!=G_TYPE_NONE||(signal.signal_flags&G_SIGNAL_NO_RECURSE))return;
    g_object_set_data(G_OBJECT(sink),"tang-repaint-guard",GINT_TO_POINTER(1));
    g_signal_connect_after(sink,"repaint-cancelled",G_CALLBACK(finish_repaint),GUINT_TO_POINTER(id));
}
/* gst-libav defaults to a per-CPU frame pool. On high-core desktops this
 * retains hundreds of MiB per HD player. Configure only the pipeline to which
 * this source belongs, before the software video decoder is activated. */
static void configure_child(GstBin *pipeline, GstBin *bin, GstElement *element, gpointer user) {
    (void)pipeline;(void)bin;(void)user;
    guard_repaint(element);
    GstElementFactory *factory=gst_element_get_factory(element);
    if(!factory || !g_str_has_prefix(gst_plugin_feature_get_name(factory),"avdec_"))return;
    GParamSpec *prop=g_object_class_find_property(G_OBJECT_GET_CLASS(element),"max-threads");
    if(prop && (prop->flags&G_PARAM_WRITABLE))g_object_set(element,"max-threads",3,NULL);
}
static void bound_decoders(GstBaseSrc *s) {
    GstObject *root=gst_object_get_parent(GST_OBJECT(s));
    if(!root)return;
    GstObject *parent;
    while((parent=gst_object_get_parent(root))){
        gst_object_unref(root);root=parent;
    }
    if(GST_IS_BIN(root) && !g_object_get_data(G_OBJECT(root),"tang-bounded-decoders")){
        g_signal_connect(root,"deep-element-added",G_CALLBACK(configure_child),NULL);
        g_object_set_data(G_OBJECT(root),"tang-bounded-decoders",GINT_TO_POINTER(1));
    }
    gst_object_unref(root);
}
static gboolean start(GstBaseSrc *s) {
    bound_decoders(s);
    TangMedia *self=(TangMedia *)s;
    struct stat m;
    GST_OBJECT_LOCK(s);
    gchar *uri=g_strdup(self->uri);
    GST_OBJECT_UNLOCK(s);
    int fd=obtain(uri);
    g_free(uri);
    if(fd<0 || fstat(fd,&m)<0 || !S_ISREG(m.st_mode) || m.st_size<=0) {
        if(fd>=0)close(fd);
        GST_ELEMENT_ERROR(s,RESOURCE,OPEN_READ,("Media is unavailable or access expired"),(NULL));
        return FALSE;
    }
    self->size=m.st_size;
    self->fd=fd;
    return TRUE;
}
static gboolean stop(GstBaseSrc *s) {
    TangMedia *self=(TangMedia *)s;
    if(self->fd>=0)close(self->fd);
    self->fd=-1;
    return TRUE;
}
static gboolean size_of(GstBaseSrc *s,guint64 *n) {
    *n=((TangMedia *)s)->size;
    return TRUE;
}
static gboolean seekable(GstBaseSrc *s) { (void)s;return TRUE; }
static GstFlowReturn fill(GstBaseSrc *s,guint64 pos,guint length,GstBuffer *buf) {
    TangMedia *self=(TangMedia *)s;
    if(pos>=self->size)return GST_FLOW_EOS;
    GstMapInfo dst;
    if(!gst_buffer_map(buf,&dst,GST_MAP_WRITE))return GST_FLOW_ERROR;
    gsize total=MIN(MIN((guint64)length,self->size-pos),dst.size);
    gsize offset=0;
    while(offset<total) {
        ssize_t got=pread(self->fd,dst.data+offset,total-offset,pos+offset);
        if(got<0 && errno==EINTR)continue;
        if(got<=0){gst_buffer_unmap(buf,&dst);return GST_FLOW_ERROR;}
        offset+=got;
    }
    gst_buffer_unmap(buf,&dst);
    gst_buffer_set_size(buf,offset);
    GST_BUFFER_OFFSET(buf)=pos;
    GST_BUFFER_OFFSET_END(buf)=pos+offset;
    return GST_FLOW_OK;
}
static GstURIType uri_type(GType unused) { (void)unused;return GST_URI_SRC; }
static const gchar * const *schemes(GType unused) {
    (void)unused;
    static const gchar *names[]={"tangmedia",NULL};
    return names;
}
static gchar *get_uri(GstURIHandler *handler) {
    GST_OBJECT_LOCK(handler);
    gchar *copy=g_strdup(((TangMedia *)handler)->uri);
    GST_OBJECT_UNLOCK(handler);
    return copy;
}
static gboolean set_uri(GstURIHandler *handler,const gchar *uri,GError **error) {
    if(!valid_uri(uri)) {
        g_set_error(error,GST_URI_ERROR,GST_URI_ERROR_BAD_URI,"Invalid workspace media reference");
        return FALSE;
    }
    TangMedia *self=(TangMedia *)handler;
    GST_OBJECT_LOCK(handler);
    g_free(self->uri);
    self->uri=g_strdup(uri);
    GST_OBJECT_UNLOCK(handler);
    return TRUE;
}
static void uri_init(gpointer iface,gpointer data) {
    (void)data;
    GstURIHandlerInterface *i=iface;
    i->get_type=uri_type;i->get_protocols=schemes;i->get_uri=get_uri;i->set_uri=set_uri;
}
static void release(GObject *obj) {
    stop(GST_BASE_SRC(obj));
    g_free(((TangMedia *)obj)->uri);
    G_OBJECT_CLASS(tang_media_parent_class)->finalize(obj);
}
static void tang_media_init(TangMedia *self) {
    self->fd=-1;
    gst_base_src_set_format(GST_BASE_SRC(self),GST_FORMAT_BYTES);
    gst_base_src_set_blocksize(GST_BASE_SRC(self),65536);
}
static void tang_media_class_init(TangMediaClass *cls) {
    static GstStaticPadTemplate src=GST_STATIC_PAD_TEMPLATE("src",GST_PAD_SRC,GST_PAD_ALWAYS,GST_STATIC_CAPS_ANY);
    GstBaseSrcClass *base=GST_BASE_SRC_CLASS(cls);
    base->start=start;base->stop=stop;base->is_seekable=seekable;base->get_size=size_of;base->fill=fill;
    G_OBJECT_CLASS(cls)->finalize=release;
    gst_element_class_add_static_pad_template(GST_ELEMENT_CLASS(cls),&src);
    gst_element_class_set_static_metadata(GST_ELEMENT_CLASS(cls),"Tang Video source","Source/File",
        "Playback of approved workspace media","Tang Video");
}
static gboolean register_source(GstPlugin *plugin) {
    return gst_element_register(plugin,"tangmediasrc",GST_RANK_PRIMARY+20,tang_media_get_type());
}
GST_PLUGIN_DEFINE(GST_VERSION_MAJOR,GST_VERSION_MINOR,tangmedia,"Tang Video workspace source",
                  register_source,TANG_VERSION,"LGPL","tang-video","https://localhost/")
