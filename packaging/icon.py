"""Rasterize the application icon with the Ubuntu librsvg library."""
import ctypes as c
from pathlib import Path
path = Path(__file__).resolve().parent.parent / 'apps' / 'desktop' / 'assets'
rsvg = c.CDLL('librsvg-2.so.2')
cairo = c.CDLL('libcairo.so.2')
rsvg.rsvg_handle_new_from_file.restype = c.c_void_p
cairo.cairo_image_surface_create.restype = c.c_void_p
cairo.cairo_create.restype = c.c_void_p
handle = c.c_void_p(rsvg.rsvg_handle_new_from_file(bytes(path / 'icon.svg'), None))
assert handle.value
surface = c.c_void_p(cairo.cairo_image_surface_create(0, 256, 256))
canvas = c.c_void_p(cairo.cairo_create(surface))
cairo.cairo_scale(canvas, c.c_double(.5), c.c_double(.5))
assert rsvg.rsvg_handle_render_cairo(handle, canvas)
assert not cairo.cairo_surface_write_to_png(surface, bytes(path/'icon.png'))
