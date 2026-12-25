/* libretro's log callback is printf-style (C varargs), which stable Rust can't define.
 * This shim formats the message and passes the finished line to Rust (core.rs). Some cores
 * (mupen64plus-next) call the log callback without checking it, so the host must provide one. */
#include <stdarg.h>
#include <stdio.h>

typedef void (*discd_log_sink_t)(unsigned level, const char *msg);

static discd_log_sink_t sink;

void discd_set_log_sink(discd_log_sink_t s) { sink = s; }

void discd_retro_log(unsigned level, const char *fmt, ...)
{
    char buf[1024];
    va_list ap;
    if (!fmt)
        return;
    va_start(ap, fmt);
    vsnprintf(buf, sizeof buf, fmt, ap);
    va_end(ap);
    if (sink)
        sink(level, buf);
}
