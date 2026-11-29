/* Development check: run a GLSL compute shader on the real OpenGL driver
 * (EGL, no window) and print its output buffer.
 *
 *   glrun shader.comp            -> one hex word per line on stdout
 *
 * Binding 0 (std430, readonly): `float inp[256]`, deterministic inputs
 * that include special values (see fill()). Binding 1: `uint outp[4096]`,
 * zero-initialised. The shader is dispatched as one work group of
 * `local_size_x` invocations (declared by the shader).
 * Build: cc -O2 -o glrun glrun.c -lEGL -lGL */
#define GL_GLEXT_PROTOTYPES
#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <GL/gl.h>
#include <GL/glext.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void fill(float *v) {
    const float special[] = {0.0f, -0.0f, 1.0f, -1.0f, 0.5f, 2.0f, 3.0f, 16777216.0f, 16777217.0f, 1e30f, -1e30f,
                             1e-30f, 1.17549435e-38f, 1e-40f, INFINITY, -INFINITY, NAN, 0.1f, 1.0f / 3.0f, 255.0f,
                             2147483520.0f, -2147483648.0f, 4294967040.0f, 65504.0f, 7.0f, -7.0f, 0.25f, 100.0f};
    size_t n = sizeof special / sizeof *special;
    uint32_t s = 12345;
    for (int i = 0; i < 256; i++) {
        if ((size_t)i < n) { v[i] = special[i]; continue; }
        s = s * 1664525u + 1013904223u;
        float f = (float)(s >> 8) / (float)(1 << 24);
        v[i] = (i % 3 == 0) ? f * 200.0f - 100.0f : (i % 3 == 1) ? floorf(f * 64.0f) - 32.0f : f;
    }
}

int main(int argc, char **argv) {
    if (argc != 2) { fprintf(stderr, "usage: glrun shader.comp\n"); return 2; }
    FILE *fp = fopen(argv[1], "rb");
    if (!fp) { perror(argv[1]); return 2; }
    static char src[1 << 20];
    size_t len = fread(src, 1, sizeof src - 1, fp);
    src[len] = 0;
    fclose(fp);

    PFNEGLQUERYDEVICESEXTPROC qd = (PFNEGLQUERYDEVICESEXTPROC)eglGetProcAddress("eglQueryDevicesEXT");
    PFNEGLGETPLATFORMDISPLAYEXTPROC gpd = (PFNEGLGETPLATFORMDISPLAYEXTPROC)eglGetProcAddress("eglGetPlatformDisplayEXT");
    EGLDeviceEXT devs[8];
    EGLint ndev = 0;
    EGLDisplay dpy = EGL_NO_DISPLAY;
    if (qd && gpd && qd(8, devs, &ndev) && ndev > 0) dpy = gpd(EGL_PLATFORM_DEVICE_EXT, devs[0], NULL);
    if (dpy == EGL_NO_DISPLAY) dpy = eglGetDisplay(EGL_DEFAULT_DISPLAY);
    if (!eglInitialize(dpy, NULL, NULL)) { fprintf(stderr, "eglInitialize failed\n"); return 3; }
    eglBindAPI(EGL_OPENGL_API);
    EGLint cattr[] = {EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_BIT, EGL_NONE};
    EGLConfig cfg;
    EGLint ncfg = 0;
    eglChooseConfig(dpy, cattr, &cfg, 1, &ncfg);
    EGLint xattr[] = {EGL_CONTEXT_MAJOR_VERSION, 4, EGL_CONTEXT_MINOR_VERSION, 3, EGL_CONTEXT_OPENGL_PROFILE_MASK,
                      EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT, EGL_NONE};
    EGLContext ctx = eglCreateContext(dpy, ncfg ? cfg : NULL, EGL_NO_CONTEXT, xattr);
    if (ctx == EGL_NO_CONTEXT || !eglMakeCurrent(dpy, EGL_NO_SURFACE, EGL_NO_SURFACE, ctx)) {
        fprintf(stderr, "no OpenGL 4.3 context\n");
        return 3;
    }
    GLuint sh = glCreateShader(GL_COMPUTE_SHADER);
    const char *p = src;
    glShaderSource(sh, 1, &p, NULL);
    glCompileShader(sh);
    GLint ok = 0;
    glGetShaderiv(sh, GL_COMPILE_STATUS, &ok);
    char log[8192];
    if (!ok) { glGetShaderInfoLog(sh, sizeof log, NULL, log); fprintf(stderr, "compile error:\n%s", log); return 4; }
    GLuint prog = glCreateProgram();
    glAttachShader(prog, sh);
    glLinkProgram(prog);
    glGetProgramiv(prog, GL_LINK_STATUS, &ok);
    if (!ok) { glGetProgramInfoLog(prog, sizeof log, NULL, log); fprintf(stderr, "link error:\n%s", log); return 4; }
    float in[256];
    fill(in);
    static uint32_t out[4096];
    memset(out, 0, sizeof out);
    GLuint buf[2];
    glGenBuffers(2, buf);
    glBindBufferBase(GL_SHADER_STORAGE_BUFFER, 0, buf[0]);
    glBufferData(GL_SHADER_STORAGE_BUFFER, sizeof in, in, GL_STATIC_DRAW);
    glBindBufferBase(GL_SHADER_STORAGE_BUFFER, 1, buf[1]);
    glBufferData(GL_SHADER_STORAGE_BUFFER, sizeof out, out, GL_DYNAMIC_READ);
    glUseProgram(prog);
    glDispatchCompute(1, 1, 1);
    glMemoryBarrier(GL_ALL_BARRIER_BITS);
    glGetBufferSubData(GL_SHADER_STORAGE_BUFFER, 0, sizeof out, out);
    if (glGetError() != GL_NO_ERROR) { fprintf(stderr, "GL error\n"); return 5; }
    for (int i = 0; i < 4096; i++) printf("%08x\n", out[i]);
    printf("renderer %s\n", (const char *)glGetString(GL_RENDERER));
    return 0;
}
