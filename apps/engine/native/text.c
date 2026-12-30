/* The editor's coordinate system is centered on each composited layer.
 * Cairo uses premultiplied BGRA on the supported little-endian target. */
#include <cairo/cairo.h>
#include <pango/pangocairo.h>
#include <math.h>
#include <stdint.h>
#include <string.h>

static cairo_surface_t *canvas(unsigned char *data,int w,int h) {
  return cairo_image_surface_create_for_data(data,CAIRO_FORMAT_ARGB32,w,h,w*4);
}
static void tint(cairo_t *c,const unsigned char *rgb,double alpha){
  cairo_set_source_rgba(c,rgb[0]/255.,rgb[1]/255.,rgb[2]/255.,alpha);
}
static int release(cairo_t *c,cairo_surface_t *s){
  int ok=cairo_status(c)==CAIRO_STATUS_SUCCESS;
  cairo_destroy(c);
  cairo_surface_flush(s);
  ok=ok&&cairo_surface_status(s)==CAIRO_STATUS_SUCCESS;
  cairo_surface_destroy(s);return ok;
}
int tang_text(unsigned char *data,int w,int h,const char *text,const char *family,
              const double *style,const unsigned char *colors,int *metrics){
  cairo_surface_t *s=canvas(data,w,h);
  cairo_t *c=cairo_create(s);
  PangoLayout *layout=pango_cairo_create_layout(c);
  PangoFontDescription *desc=pango_font_description_new();
  double px=style[0]*h/100.;
  pango_font_description_set_family(desc,family);
  pango_font_description_set_absolute_size(desc,px*PANGO_SCALE);
  if(style[3])pango_font_description_set_weight(desc,PANGO_WEIGHT_BOLD);
  if(style[4])pango_font_description_set_style(desc,PANGO_STYLE_ITALIC);
  pango_layout_set_font_description(layout,desc);
  pango_context_set_language(pango_layout_get_context(layout),pango_language_from_string("zh-cn"));
  pango_layout_set_width(layout,(int)round(.92*w*PANGO_SCALE));
  pango_layout_set_wrap(layout,PANGO_WRAP_CHAR);
  pango_layout_set_alignment(layout,(PangoAlignment)style[6]);
  pango_layout_set_text(layout,text,-1);
  pango_layout_set_auto_dir(layout,FALSE);
  PangoAttrList *attrs=pango_attr_list_new();
  pango_attr_list_insert(attrs,pango_attr_line_height_new_absolute((int)round(px*1.28*PANGO_SCALE)));
  pango_layout_set_attributes(layout,attrs);
  pango_attr_list_unref(attrs);
  PangoRectangle bounds;
  pango_layout_get_extents(layout,NULL,&bounds);
  /* Feed the inspector the actual Pango layout, including glyph fallback.
   * A browser text-width estimate disagrees on CJK and wrapped lines. */
  metrics[0]=pango_layout_get_line_count(layout);
  metrics[1]=pango_layout_get_unknown_glyphs_count(layout);
  metrics[2]=0;
  PangoLayoutIter *iter=pango_layout_get_iter(layout);
  size_t len=strcspn(family,",");
  do {
    PangoLayoutRun *run=pango_layout_iter_get_run_readonly(iter);
    if(!run||!run->item->analysis.font)continue;
    PangoFontDescription *used=pango_font_describe(run->item->analysis.font);
    const char *actual=pango_font_description_get_family(used);
    if(!actual||strlen(actual)!=len||strncmp(actual,family,len))metrics[2]=1;
    pango_font_description_free(used);
    if(metrics[2])break;
  } while(pango_layout_iter_next_run(iter));
  pango_layout_iter_free(iter);
  double width=bounds.width/(double)PANGO_SCALE,height=bounds.height/(double)PANGO_SCALE;
  cairo_translate(c,w*.5,h*.5);
  if(style[1]>0){
    tint(c,colors+6,style[1]/100.);
    cairo_rectangle(c,-width/2-px*.29,-height/2-px*.05,width+px*.58,height+px*.1);
    cairo_fill(c);
  }
  double x=-width/2-bounds.x/(double)PANGO_SCALE;
  double y=-height/2-bounds.y/(double)PANGO_SCALE;
  cairo_set_line_join(c,CAIRO_LINE_JOIN_ROUND);
  if(style[5]){
    cairo_move_to(c,x,y+px*.055);
    pango_cairo_layout_path(c,layout);
    cairo_set_source_rgba(c,0,0,0,.50);
    cairo_set_line_width(c,px*(style[2]/100.+.066));
    cairo_stroke_preserve(c);cairo_fill(c);
  }
  cairo_move_to(c,x,y);pango_cairo_layout_path(c,layout);
  if(style[2]>0){
    tint(c,colors+3,1);cairo_set_line_width(c,px*style[2]/100.);cairo_stroke_preserve(c);
  }
  tint(c,colors,1);cairo_fill(c);
  pango_font_description_free(desc);g_object_unref(layout);
  return release(c,s);
}
int tang_paint(unsigned char *dest,int w,int h,unsigned char *src,int sw,int sh,const double *m){
  cairo_surface_t *s=canvas(dest,w,h);
  cairo_surface_t *input=canvas(src,sw,sh);
  cairo_t *c=cairo_create(s);
  cairo_save(c);
  cairo_rectangle(c,m[0],0,fmax(0,m[1]-m[0]),h);cairo_clip(c);
  cairo_translate(c,m[2],m[3]);
  cairo_rotate(c,m[4]);
  cairo_scale(c,m[5],m[6]);
  cairo_rectangle(c,-m[7]/2,-m[8]/2,m[7],m[8]);cairo_clip(c);
  cairo_translate(c,-m[7]/2,-m[8]/2);
  cairo_scale(c,m[7]/m[11],m[8]/m[12]);
  cairo_set_source_surface(c,input,-m[9],-m[10]);
  cairo_pattern_set_filter(cairo_get_source(c),CAIRO_FILTER_BILINEAR);
  cairo_pattern_set_extend(cairo_get_source(c),CAIRO_EXTEND_PAD);
  cairo_paint_with_alpha(c,m[13]);
  cairo_restore(c);
  if(m[14]>0){cairo_set_source_rgba(c,1,1,1,m[14]);cairo_paint(c);}
  cairo_surface_destroy(input);
  return release(c,s);
}
int tang_mask(unsigned char *dst,int w,int h,int mode,const double *params,const double *points,int n){
  cairo_surface_t *s=canvas(dst,w,h);
  cairo_t *c=cairo_create(s);
  cairo_set_source_rgba(c,1,1,1,1);
  double x=params[0]*w/100.,y=params[1]*h/100.,rx=params[2]*w/200.,ry=params[3]*h/200.;
  switch(mode){
    case 1:cairo_rectangle(c,x-rx,y-ry,rx*2,ry*2);break;
    case 2:cairo_translate(c,x,y);cairo_scale(c,rx,ry);cairo_arc(c,0,0,1,0,2*M_PI);break;
    case 3:
      for(int i=0;i<n;i++){
        double px=points[2*i]*w/100.,py=points[2*i+1]*h/100.;
        if(i==0)cairo_move_to(c,px,py);else cairo_line_to(c,px,py);
      }
      cairo_close_path(c);
      break;
  }
  cairo_fill(c);return release(c,s);
}
