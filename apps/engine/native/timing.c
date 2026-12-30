/* SPDX-License-Identifier: LGPL-2.1-or-later
 * Timestamp-accurate random access for the preview and VFR compositor.
 * Only a single validated file is passed in. The demuxer may not open any
 * secondary URLs. Decode order, GOP layout and output frame rate are independent.
 */
#define _FILE_OFFSET_BITS 64
#include <libavformat/avformat.h>
#include <libavcodec/avcodec.h>
#include <libavutil/imgutils.h>
#include <libswscale/swscale.h>
#include <errno.h>
#include <sys/stat.h>
#include <unistd.h>
#include <fcntl.h>
#include <string.h>
typedef struct {
    int fd,stream,ended;
    AVFormatContext *fmt;
    AVIOContext *io;
    AVCodecContext *codec;
    AVPacket *packet;
    AVFrame *frame,*next;
    struct SwsContext *scale;
    uint8_t *rgba[4];
    int stride[4],width,height;
    int64_t base,current,following;
    AVRational tb;
} Reader;
static int read_local(void *opaque,uint8_t *b,int n) {
    Reader *r=opaque;
    ssize_t count;
    do{count=read(r->fd,b,n);}while(count<0&&errno==EINTR);
    if(count==0)return AVERROR_EOF;
    return count<0?AVERROR(errno):(int)count;
}
static int64_t seek_local(void *opaque,int64_t pos,int whence) {
    Reader *r=opaque;
    if(whence&AVSEEK_SIZE) {
        struct stat info;
        return fstat(r->fd,&info)==0?info.st_size:AVERROR(errno);
    }
    off_t off=lseek(r->fd,pos,whence&~AVSEEK_FORCE);
    return off<0?AVERROR(errno):off;
}
static int reject_open(AVFormatContext *f,AVIOContext **p,const char *url,int flags,AVDictionary **options) {
    (void)f;(void)p;(void)url;(void)flags;(void)options;
    return AVERROR(EACCES);
}
void tang_reader_free(Reader *r) {
    if(!r)return;
    if(r->scale)sws_freeContext(r->scale);
    av_freep(&r->rgba[0]);
    av_frame_free(&r->frame);av_frame_free(&r->next);av_packet_free(&r->packet);
    avcodec_free_context(&r->codec);
    avformat_close_input(&r->fmt);
    if(r->io)av_freep(&r->io->buffer);
    avio_context_free(&r->io);
    if(r->fd>=0)close(r->fd);
    av_free(r);
}
Reader *tang_reader_open(int fd) {
    Reader *r=av_mallocz(sizeof(*r));
    if(!r)return NULL;
    r->fd=fcntl(fd,F_DUPFD_CLOEXEC,3);
    r->fmt=avformat_alloc_context();
    if(r->fd<0||!r->fmt)goto failed;
    uint8_t *buf=av_malloc(65536);
    if(!buf)goto failed;
    r->io=avio_alloc_context(buf,65536,0,r,read_local,NULL,seek_local);
    if(!r->io){av_free(buf);goto failed;}
    r->fmt->pb=r->io;
    r->fmt->io_open=reject_open;
    r->fmt->flags|=AVFMT_FLAG_CUSTOM_IO;
    r->fmt->max_streams=128;
    if(avformat_open_input(&r->fmt,NULL,NULL,NULL)<0||avformat_find_stream_info(r->fmt,NULL)<0)goto failed;
    r->stream=-1;
    for(unsigned i=0;i<r->fmt->nb_streams;i++) {
        const AVStream *s=r->fmt->streams[i];
        if(s->codecpar->codec_type==AVMEDIA_TYPE_VIDEO && !(s->disposition&AV_DISPOSITION_ATTACHED_PIC)) {
            r->stream=(int)i;break;
        }
    }
    if(r->stream<0)goto failed;
    const AVStream *stream=r->fmt->streams[r->stream];
    const AVCodec *codec=avcodec_find_decoder(stream->codecpar->codec_id);
    if(!codec)goto failed;
    r->tb=stream->time_base;
    r->base=r->fmt->start_time!=AV_NOPTS_VALUE?av_rescale_q(r->fmt->start_time,AV_TIME_BASE_Q,r->tb):
          (stream->start_time!=AV_NOPTS_VALUE?stream->start_time:0);
    r->codec=avcodec_alloc_context3(codec);
    if(!r->codec||avcodec_parameters_to_context(r->codec,stream->codecpar)<0)goto failed;
    r->codec->thread_count=4;
    r->codec->max_pixels=67108864;
    r->codec->pkt_timebase=r->tb;
    if(avcodec_open2(r->codec,codec,NULL)<0)goto failed;
    r->packet=av_packet_alloc();r->frame=av_frame_alloc();r->next=av_frame_alloc();
    r->current=r->following=AV_NOPTS_VALUE;
    if(!r->packet||!r->frame||!r->next)goto failed;
    return r;
failed:
    tang_reader_free(r);
    return NULL;
}
static int next_frame(Reader *r) {
    for(;;){
        int rc=avcodec_receive_frame(r->codec,r->next);
        if(rc==0) {
            r->following=r->next->best_effort_timestamp;
            if(r->following==AV_NOPTS_VALUE)r->following=r->current==AV_NOPTS_VALUE?r->base:r->current+FFMAX(1,r->frame->duration);
            return 1;
        }
        if(rc==AVERROR_EOF||r->ended)return 0;
        if(rc!=AVERROR(EAGAIN))return -1;
        do{
            av_packet_unref(r->packet);
            rc=av_read_frame(r->fmt,r->packet);
        }while(rc==0&&r->packet->stream_index!=r->stream);
        if(rc==AVERROR_EOF){r->ended=1;avcodec_send_packet(r->codec,NULL);continue;}
        if(rc<0||avcodec_send_packet(r->codec,r->packet)<0)return -1;
    }
}
static int position(Reader *r,int64_t target) {
    if((r->current==AV_NOPTS_VALUE && target-r->base>av_rescale_q(1,(AVRational){1,2},r->tb)) ||
        (r->current!=AV_NOPTS_VALUE&&(target<r->current||target-r->current>av_rescale_q(1,(AVRational){1,2},r->tb)))){
        if(av_seek_frame(r->fmt,r->stream,target,AVSEEK_FLAG_BACKWARD)<0&&
           av_seek_frame(r->fmt,r->stream,r->base,AVSEEK_FLAG_BACKWARD)<0)return -1;
        avcodec_flush_buffers(r->codec);
        av_frame_unref(r->frame);av_frame_unref(r->next);
        r->current=r->following=AV_NOPTS_VALUE;r->ended=0;
    }
    for(;;){
        if(r->following==AV_NOPTS_VALUE) {
            int rc=next_frame(r);
            if(rc<0)return -1;
            if(!rc)break;
        }
        if(r->current!=AV_NOPTS_VALUE&&r->following>target)break;
        av_frame_unref(r->frame);
        av_frame_move_ref(r->frame,r->next);
        r->current=r->following;r->following=AV_NOPTS_VALUE;
        if(r->current>=target)break;
    }
    return r->current==AV_NOPTS_VALUE?-1:0;
}
/* Return the first whole millisecond in the adjacent presentation
 * interval. For backward steps, seek to the tick before the current
 * frame. Decoding rather than subtracting an average also handles B-frames
 * and variable holds. The demuxer, seek limits and watchdog are shared. */
int64_t tang_reader_step(Reader *r,int64_t ms,int direction) {
    if(!r||ms<0||(direction!=1&&direction!=-1))return -1;
    const AVRational milli={1,1000};
    int64_t target=r->base+av_rescale_q_rnd(ms,milli,r->tb,AV_ROUND_DOWN);
    if(position(r,target)<0)return -1;
    int64_t pts=r->current;
    if(direction<0){
        if(pts<=r->base)return 0;
        if(position(r,pts-1)<0)return -1;
        pts=r->current;
    }else{
        if(r->following==AV_NOPTS_VALUE&&next_frame(r)<0)return -1;
        if(r->following!=AV_NOPTS_VALUE)pts=r->following;
    }
    return FFMAX(0,av_rescale_q_rnd(pts-r->base,r->tb,milli,AV_ROUND_UP));
}

int tang_reader_at(Reader *r,int64_t us,uint8_t *dst,int w,int h,int rotation,int64_t *pts) {
    if(!r||us<0||!dst||w<=0||h<=0||(uint64_t)w*h>16777216)return -1;
    int64_t target=r->base+av_rescale_q_rnd(us,AV_TIME_BASE_Q,r->tb,AV_ROUND_DOWN);
    if(position(r,target)<0)return -1;
    *pts=av_rescale_q(r->current-r->base,r->tb,AV_TIME_BASE_Q);
    int sw=rotation%180?h:w,sh=rotation%180?w:h;
    if(sw!=r->width||sh!=r->height){
        av_freep(&r->rgba[0]);
        if(av_image_alloc(r->rgba,r->stride,sw,sh,AV_PIX_FMT_BGRA,64)<0)return -1;
        r->width=sw;r->height=sh;
    }
    AVFrame *a=r->frame;
    r->scale=sws_getCachedContext(r->scale,a->width,a->height,a->format,sw,sh,AV_PIX_FMT_BGRA,SWS_BICUBIC,NULL,NULL,NULL);
    if(!r->scale||sws_scale(r->scale,(const uint8_t *const *)a->data,a->linesize,0,a->height,r->rgba,r->stride)!=sh)return -1;
    for(int y=0;y<sh;y++){
        const uint8_t *src=r->rgba[0]+y*r->stride[0];
        if(!rotation){memcpy(dst+4*y*w,src,(size_t)w*4);continue;}
        for(int x=0;x<sw;x++){
            int ox=x,oy=y;
            if(rotation==90){ox=y;oy=h-1-x;}
            if(rotation==180){ox=w-1-x;oy=h-1-y;}
            if(rotation==270){ox=w-1-y;oy=x;}
            memcpy(dst+4*(oy*w+ox),src+4*x,4);
        }
    }
    return 0;
}
/* Return one JPEG through an already opened file, never a renderer-supplied
 * path. Work at view size instead of transferring UHD buffers over IPC. */
int tang_save_jpeg(int fd,const uint8_t *pixels,int w,int h) {
    if(!pixels||fd<0||w<2||h<2||w>2048||h>2048||(w&1)||(h&1))return -1;
    const AVCodec *codec=avcodec_find_encoder(AV_CODEC_ID_MJPEG);
    if(!codec)return -1;
    int rc=-1;
    AVCodecContext *enc=avcodec_alloc_context3(codec);
    AVFrame *f=av_frame_alloc();
    AVPacket *packet=av_packet_alloc();
    struct SwsContext *scale=sws_getContext(w,h,AV_PIX_FMT_BGRA,w,h,AV_PIX_FMT_YUV420P,SWS_FAST_BILINEAR,NULL,NULL,NULL);
    if(!enc||!packet||!f||!scale)goto done;
    const int *coeff=sws_getCoefficients(SWS_CS_DEFAULT);
    sws_setColorspaceDetails(scale,coeff,1,coeff,1,0,1<<16,1<<16);
    enc->width=f->width=w;enc->height=f->height=h;enc->pix_fmt=f->format=AV_PIX_FMT_YUV420P;
    enc->color_range=f->color_range=AVCOL_RANGE_JPEG;
    enc->time_base=(AVRational){1,25};enc->thread_count=1;enc->flags|=AV_CODEC_FLAG_QSCALE;
    enc->global_quality=f->quality=FF_QP2LAMBDA*3;f->pts=0;
    if(avcodec_open2(enc,codec,NULL)<0||av_frame_get_buffer(f,32)<0)goto done;
    const uint8_t *src[4]={pixels,NULL,NULL,NULL};int stride[4]={w*4,0,0,0};
    if(sws_scale(scale,src,stride,0,h,f->data,f->linesize)!=h)goto done;
    if(avcodec_send_frame(enc,f)<0||avcodec_receive_packet(enc,packet)<0||packet->size<=0)goto done;
    for(int off=0;off<packet->size;){
        ssize_t n=write(fd,packet->data+off,(size_t)(packet->size-off));
        if(n<0 && errno==EINTR)continue;
        if(n<=0)goto done;
        off+=(int)n;
    }
    rc=0;
done:
    sws_freeContext(scale);av_packet_free(&packet);av_frame_free(&f);avcodec_free_context(&enc);
    return rc;
}
