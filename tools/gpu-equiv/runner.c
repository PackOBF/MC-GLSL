#define GL_GLEXT_PROTOTYPES
#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <GL/gl.h>
#include <GL/glext.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "runner.h"

static char error_text[8192], device[2048];
static GLuint framebuffer, attachments[MAX_OUTPUTS], depth_attachment, tf_buffer;
static int fbo_width, fbo_outputs;
static const float clear_color[] = {-731.f, -732.f, -733.f, -734.f};
static const float clear_depth = 1.f;

const char *gpu_error(void) { return error_text; }
int gpu_fail(const char *fmt, ...) {
    va_list args;
    va_start(args, fmt);
    vsnprintf(error_text, sizeof error_text, fmt, args);
    va_end(args);
    return 0;
}

static int gl_ok(const char *operation) {
    GLenum error = glGetError();
    if (error == GL_NO_ERROR) return 1;
    while (glGetError() != GL_NO_ERROR) {}
    return gpu_fail("%s: GL error 0x%x", operation, error);
}

static int start_display(EGLDisplay display) {
    if (display == EGL_NO_DISPLAY || !eglInitialize(display, NULL, NULL)) return 0;
    if (!eglBindAPI(EGL_OPENGL_API)) {
        eglTerminate(display);
        return 0;
    }
    EGLint config_attributes[] = {EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_BIT, EGL_NONE};
    EGLConfig config;
    EGLint count = 0;
    eglChooseConfig(display, config_attributes, &config, 1, &count);
    EGLint context_attributes[] = {
        EGL_CONTEXT_MAJOR_VERSION, 4, EGL_CONTEXT_MINOR_VERSION, 3,
        EGL_CONTEXT_OPENGL_PROFILE_MASK, EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT, EGL_NONE,
    };
    EGLContext context = eglCreateContext(display, count ? config : NULL, EGL_NO_CONTEXT, context_attributes);
    if (context != EGL_NO_CONTEXT) {
        if (eglMakeCurrent(display, EGL_NO_SURFACE, EGL_NO_SURFACE, context)) return 1;
        if (count) {
            const EGLint surface_attributes[] = {EGL_WIDTH, 1, EGL_HEIGHT, 1, EGL_NONE};
            EGLSurface surface = eglCreatePbufferSurface(display, config, surface_attributes);
            if (surface != EGL_NO_SURFACE) {
                if (eglMakeCurrent(display, surface, surface, context)) return 1;
                eglDestroySurface(display, surface);
            }
        }
        eglDestroyContext(display, context);
    }
    eglTerminate(display);
    return 0;
}

const char *gpu_init(int allow_software) {
    PFNEGLQUERYDEVICESEXTPROC query = (PFNEGLQUERYDEVICESEXTPROC)eglGetProcAddress("eglQueryDevicesEXT");
    PFNEGLGETPLATFORMDISPLAYEXTPROC platform =
        (PFNEGLGETPLATFORMDISPLAYEXTPROC)eglGetProcAddress("eglGetPlatformDisplayEXT");
    PFNEGLQUERYDEVICESTRINGEXTPROC describe = (PFNEGLQUERYDEVICESTRINGEXTPROC)eglGetProcAddress("eglQueryDeviceStringEXT");
    EGLDeviceEXT devices[32];
    EGLint count = 0;
    int ready = 0;
    if (query && platform && query(32, devices, &count)) {
        for (int i = 0; i < count && !ready; ++i) {
            const char *extensions = describe ? describe(devices[i], EGL_EXTENSIONS) : NULL;
            if (!allow_software && extensions && strstr(extensions, "EGL_MESA_device_software")) continue;
            ready = start_display(platform(EGL_PLATFORM_DEVICE_EXT, devices[i], NULL));
        }
    }
    if (!ready) ready = start_display(eglGetDisplay(EGL_DEFAULT_DISPLAY));
    if (!ready && allow_software && platform)
        ready = start_display(platform(EGL_PLATFORM_SURFACELESS_MESA, EGL_DEFAULT_DISPLAY, NULL));
    if (!ready) {
        gpu_fail("EGL could not create an OpenGL 4.3 core context");
        return NULL;
    }
    const char *renderer = (const char *)glGetString(GL_RENDERER);
    const char *vendor = (const char *)glGetString(GL_VENDOR);
    const char *version = (const char *)glGetString(GL_VERSION);
    if (!allow_software && (strstr(renderer, "llvmpipe") || strstr(renderer, "softpipe") ||
                            strstr(renderer, "Software Rasterizer") || strstr(renderer, "SwiftShader"))) {
        gpu_fail("software renderer refused: %s", renderer);
        return NULL;
    }
    snprintf(device, sizeof device, "%s | %s | %s", renderer, vendor, version);
    glGenFramebuffers(1, &framebuffer);
    glGenBuffers(1, &tf_buffer);
    glEnable(GL_DEPTH_TEST);
    glDepthFunc(GL_ALWAYS);
    glEnable(GL_PROGRAM_POINT_SIZE);
    glDisable(GL_DITHER);
    glProvokingVertex(GL_LAST_VERTEX_CONVENTION);
    if (!gl_ok("initializing GL state")) return NULL;
    return device;
}

static GLuint compile(GLenum type, const char *source) {
    GLuint shader = glCreateShader(type);
    glShaderSource(shader, 1, &source, NULL);
    glCompileShader(shader);
    GLint ok;
    glGetShaderiv(shader, GL_COMPILE_STATUS, &ok);
    if (ok) return shader;
    char log[7500];
    glGetShaderInfoLog(shader, sizeof log, NULL, log);
    gpu_fail("%s compilation failed:\n%s", type == GL_VERTEX_SHADER ? "vertex" : "fragment", log);
    glDeleteShader(shader);
    return 0;
}

static GLuint link(GLuint vs, GLuint fs, const char *attributes, int count, const char **varyings) {
    GLuint program = glCreateProgram();
    glAttachShader(program, vs);
    if (fs) glAttachShader(program, fs);
    for (GLuint slot = 0; *attributes; ++slot) {
        char attr[256];
        size_t n = strcspn(attributes, "\n");
        if (n >= sizeof attr) {
            gpu_fail("attribute name exceeds %zu bytes", sizeof attr - 1);
            glDeleteProgram(program);
            return 0;
        }
        if (n) {
            memcpy(attr, attributes, n);
            attr[n] = '\0';
            glBindAttribLocation(program, slot, attr);
        }
        attributes += n;
        if (*attributes) ++attributes;
    }
    if (count) glTransformFeedbackVaryings(program, count, varyings, GL_INTERLEAVED_ATTRIBS);
    if (fs && !count) glProgramParameteri(program, GL_PROGRAM_BINARY_RETRIEVABLE_HINT, GL_TRUE);
    glLinkProgram(program);
    GLint ok;
    glGetProgramiv(program, GL_LINK_STATUS, &ok);
    if (ok) return program;
    char log[7500];
    glGetProgramInfoLog(program, sizeof log, NULL, log);
    gpu_fail("%slink failed:\n%s", count ? "transform-feedback " : fs ? "render " : "vertex reflection ", log);
    glDeleteProgram(program);
    return 0;
}

/* Map driver-facing varying names to their original coordinated identity. */
static void canonical_name(const char *name, const char *mapping, char *out, size_t capacity) {
    size_t length = strlen(name);
    for (const char *line = mapping; *line;) {
        const char *tab = strchr(line, '\t');
        const char *end = strchr(line, '\n');
        if (!tab || !end || tab >= end) break;
        if ((size_t)(tab - line) == length && strncmp(line, name, length) == 0) {
            snprintf(out, capacity, "%.*s", (int)(end - tab - 1), tab + 1);
            return;
        }
        line = end + 1;
    }
    snprintf(out, capacity, "%s", name);
}

int gpu_link(const char *vertex, const char *fragment, const char *attributes,
             const char *mapping, Programs *program) {
    memset(program, 0, sizeof *program);
    GLuint vs = compile(GL_VERTEX_SHADER, vertex);
    if (!vs) return 0;
    GLuint fs = compile(GL_FRAGMENT_SHADER, fragment);
    GLuint vertex_only = 0;
    if (!fs) goto cleanup;
    program->render = link(vs, fs, attributes, 0, NULL);
    if (!program->render) goto cleanup;
    vertex_only = link(vs, 0, attributes, 0, NULL);
    if (!vertex_only) goto cleanup;
    GLint count = 0;
    glGetProgramInterfaceiv(vertex_only, GL_PROGRAM_OUTPUT, GL_ACTIVE_RESOURCES, &count);
    char names[64][256];
    char keys[66][256];
    const char *varyings[66] = {"gl_Position"};
    if (count > 64) {
        gpu_fail("too many vertex outputs for feedback: %d", count);
        goto cleanup;
    }
    int n = 1;
    for (int i = 0; i < count; ++i) {
        char *name = names[i];
        glGetProgramResourceName(vertex_only, GL_PROGRAM_OUTPUT, i, sizeof names[0], NULL, name);
        if (strncmp(name, "gl_", 3) == 0) continue;
        char *bracket = strstr(name, "[0]");
        if (bracket && bracket[3] == '\0') *bracket = '\0';
        varyings[n] = name;
        canonical_name(name, mapping, keys[n++], sizeof keys[0]);
    }
    if (strstr(vertex, "gl_PointSize")) {
        varyings[n] = "gl_PointSize";
        strcpy(keys[n++], "gl_PointSize");
    }
    for (int i = 1; i < n; ++i) {
        for (int j = i + 1; j < n; ++j) {
            if (strcmp(keys[i], keys[j]) <= 0) continue;
            const char *name = varyings[i];
            varyings[i] = varyings[j];
            varyings[j] = name;
            char key[256];
            strcpy(key, keys[i]);
            strcpy(keys[i], keys[j]);
            strcpy(keys[j], key);
        }
    }
    program->feedback = link(vs, fs, attributes, n, varyings);
cleanup:
    if (vertex_only) glDeleteProgram(vertex_only);
    if (fs) glDeleteShader(fs);
    glDeleteShader(vs);
    if (program->feedback && gl_ok("linking programs")) return 1;
    gpu_delete(program);
    return 0;
}

void gpu_delete(Programs *program) {
    if (program->render) glDeleteProgram(program->render);
    if (program->feedback) glDeleteProgram(program->feedback);
    memset(program, 0, sizeof *program);
}

static int color_outputs(GLuint program) {
    GLint count = 0;
    glGetProgramInterfaceiv(program, GL_PROGRAM_OUTPUT, GL_ACTIVE_RESOURCES, &count);
    int outputs = 0;
    for (int i = 0; i < count; ++i) {
        GLenum properties[] = {GL_LOCATION, GL_TYPE, GL_ARRAY_SIZE, GL_LOCATION_INDEX};
        GLint fields[4];
        glGetProgramResourceiv(program, GL_PROGRAM_OUTPUT, i, 4, properties, 4, NULL, fields);
        if (fields[0] < 0) continue;
        GLenum type = (GLenum)fields[1];
        if ((type != GL_FLOAT && type != GL_FLOAT_VEC2 && type != GL_FLOAT_VEC3 && type != GL_FLOAT_VEC4) ||
            fields[3] != 0 || fields[0] + fields[2] > MAX_OUTPUTS) {
            gpu_fail("unsupported fragment output at location %d (type 0x%x)", fields[0], type);
            return -1;
        }
        outputs |= ((1 << fields[2]) - 1) << fields[0];
    }
    return outputs;
}

static int prepare_target(int width, int outputs) {
    glBindFramebuffer(GL_FRAMEBUFFER, framebuffer);
    glViewport(0, 0, width, width);
    if (fbo_width == width && fbo_outputs == outputs) return 1;
    glActiveTexture(GL_TEXTURE0);
    glDeleteTextures(MAX_OUTPUTS, attachments);
    glDeleteTextures(1, &depth_attachment);
    memset(attachments, 0, sizeof attachments);
    glGenTextures(MAX_OUTPUTS, attachments);
    GLenum draw_buffers[MAX_OUTPUTS];
    for (int i = 0; i < MAX_OUTPUTS; ++i) {
        GLenum att = GL_COLOR_ATTACHMENT0 + i;
        int present = (outputs & (1 << i)) != 0;
        draw_buffers[i] = present ? att : GL_NONE;
        if (present) {
            glBindTexture(GL_TEXTURE_2D, attachments[i]);
            glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA32F, width, width);
        }
        glFramebufferTexture2D(GL_FRAMEBUFFER, att, GL_TEXTURE_2D, present ? attachments[i] : 0, 0);
    }
    glGenTextures(1, &depth_attachment);
    glBindTexture(GL_TEXTURE_2D, depth_attachment);
    glTexStorage2D(GL_TEXTURE_2D, 1, GL_DEPTH_COMPONENT32F, width, width);
    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, depth_attachment, 0);
    glDrawBuffers(MAX_OUTPUTS, draw_buffers);
    glReadBuffer(GL_NONE);
    if (glCheckFramebufferStatus(GL_FRAMEBUFFER) != GL_FRAMEBUFFER_COMPLETE)
        return gpu_fail("RGBA32F framebuffer is incomplete");
    if (!gl_ok("allocating framebuffer")) return 0;
    fbo_width = width;
    fbo_outputs = outputs;
    return 1;
}

static void clear_target(int outputs) {
    for (int i = 0; i < MAX_OUTPUTS; ++i) {
        if (outputs & (1 << i)) glClearBufferfv(GL_COLOR, i, clear_color);
    }
    glClearBufferfv(GL_DEPTH, 0, &clear_depth);
}

static void draw(const Fixture *fixture) {
    if (fixture->indexed) glDrawElements(fixture->mode, fixture->draw_count, GL_UNSIGNED_INT, NULL);
    else glDrawArrays(fixture->mode, 0, fixture->draw_count);
}

static int target_words(int outputs) {
    int count = 1;
    for (int i = 0; i < MAX_OUTPUTS; ++i) if (outputs & (1 << i)) count += 4;
    return count;
}

static int render(GLuint program, const Fixture *fixture, int width, int outputs, uint32_t *data) {
    glUseProgram(program);
    bind_fixture(fixture);
    clear_target(outputs);
    draw(fixture);
    size_t pixels = (size_t)width * width;
    glReadPixels(0, 0, width, width, GL_DEPTH_COMPONENT, GL_FLOAT, data);
    data += pixels;
    for (int i = 0; i < MAX_OUTPUTS; ++i) {
        if (!(outputs & (1 << i))) continue;
        glReadBuffer(GL_COLOR_ATTACHMENT0 + i);
        glReadPixels(0, 0, width, width, GL_RGBA, GL_FLOAT, data);
        data += pixels * 4;
    }
    return gl_ok("drawing and reading pixels");
}

static int varying_words(GLenum type) {
    switch (type) {
        case GL_FLOAT: case GL_INT: case GL_UNSIGNED_INT: return 1;
        case GL_FLOAT_VEC2: case GL_INT_VEC2: case GL_UNSIGNED_INT_VEC2: return 2;
        case GL_FLOAT_VEC3: case GL_INT_VEC3: case GL_UNSIGNED_INT_VEC3: return 3;
        case GL_FLOAT_VEC4: case GL_INT_VEC4: case GL_UNSIGNED_INT_VEC4: case GL_FLOAT_MAT2: return 4;
        case GL_FLOAT_MAT3: return 9;
        case GL_FLOAT_MAT4: return 16;
        case GL_FLOAT_MAT2x3: case GL_FLOAT_MAT3x2: return 6;
        case GL_FLOAT_MAT2x4: case GL_FLOAT_MAT4x2: return 8;
        case GL_FLOAT_MAT3x4: case GL_FLOAT_MAT4x3: return 12;
        default: return 0;
    }
}

static int integer_varying(GLenum type) {
    switch (type) {
        case GL_INT: case GL_UNSIGNED_INT:
        case GL_INT_VEC2: case GL_INT_VEC3: case GL_INT_VEC4:
        case GL_UNSIGNED_INT_VEC2: case GL_UNSIGNED_INT_VEC3: case GL_UNSIGNED_INT_VEC4: return 1;
        default: return 0;
    }
}

static int feedback_layout(GLuint a, GLuint b, const char *mapping, unsigned char *integer, int capacity) {
    GLint na, nb;
    glGetProgramiv(a, GL_TRANSFORM_FEEDBACK_VARYINGS, &na);
    glGetProgramiv(b, GL_TRANSFORM_FEEDBACK_VARYINGS, &nb);
    if (na != nb) return -1;
    int words = 0;
    for (int i = 0; i < na; ++i) {
        char name_a[256], name_b[256];
        GLsizei size_a, size_b;
        GLenum type_a, type_b;
        glGetTransformFeedbackVarying(a, i, sizeof name_a, NULL, &size_a, &type_a, name_a);
        glGetTransformFeedbackVarying(b, i, sizeof name_b, NULL, &size_b, &type_b, name_b);
        char canonical[256];
        canonical_name(name_b, mapping, canonical, sizeof canonical);
        if (size_a != size_b || type_a != type_b || strcmp(name_a, canonical) != 0) return -1;
        int n = varying_words(type_a) * size_a;
        if (!n || n > capacity - words) {
            gpu_fail("unsupported transform feedback layout for %s (type 0x%x)", name_a, type_a);
            return 0;
        }
        memset(integer + words, integer_varying(type_a), n);
        words += n;
    }
    return words;
}

static int feedback(GLuint program, const Fixture *fixture, size_t bytes, uint32_t *data) {
    glUseProgram(program);
    bind_fixture(fixture);
    glBindBuffer(GL_TRANSFORM_FEEDBACK_BUFFER, tf_buffer);
    glBufferData(GL_TRANSFORM_FEEDBACK_BUFFER, (GLsizeiptr)bytes, NULL, GL_STREAM_READ);
    glBindBufferBase(GL_TRANSFORM_FEEDBACK_BUFFER, 0, tf_buffer);
    glEnable(GL_RASTERIZER_DISCARD);
    glBeginTransformFeedback(GL_POINTS);
    glDrawArrays(GL_POINTS, 0, fixture->vertex_count);
    glEndTransformFeedback();
    glDisable(GL_RASTERIZER_DISCARD);
    glGetBufferSubData(GL_TRANSFORM_FEEDBACK_BUFFER, 0, (GLsizeiptr)bytes, data);
    return gl_ok("capturing vertex outputs");
}

static uint32_t ulp_distance(uint32_t a, uint32_t b, Comparison *stats) {
    if ((a & 0x7f800000u) == 0x7f800000u || (b & 0x7f800000u) == 0x7f800000u) {
        ++stats->nonfinite_word_differences;
        return 0;
    }
    /* Use a monotonic float ordering with -0 and +0 at the same ULP position.
       Their different representations still count as a bitwise difference. */
    a = (a & 0x80000000u) ? 0x80000000u - (a & 0x7fffffffu) : 0x80000000u + a;
    b = (b & 0x80000000u) ? 0x80000000u - (b & 0x7fffffffu) : 0x80000000u + b;
    uint32_t distance = a < b ? b - a : a - b;
    if (distance > stats->max_ulp) stats->max_ulp = distance;
    return distance;
}

static void compare_pixels(size_t pixels, int words, const uint32_t *a, const uint32_t *b, Comparison *stats) {
    uint32_t sentinel[4], depth_sentinel;
    memcpy(sentinel, clear_color, sizeof sentinel);
    memcpy(&depth_sentinel, &clear_depth, sizeof depth_sentinel);
    for (size_t p = 0; p < pixels; ++p) {
        int wrote = a[p] != depth_sentinel;
        int changed = a[p] != b[p];
        if (changed) {
            ++stats->differing_depth_words;
            uint32_t ulp = ulp_distance(a[p], b[p], stats);
            if (ulp > stats->max_depth_ulp) stats->max_depth_ulp = ulp;
        }
        for (int c = 0; c < (words - 1) / 4; ++c) {
            for (int ch = 0; ch < 4; ++ch) {
                size_t offset = pixels * (1 + 4 * c) + 4 * p + ch;
                wrote |= a[offset] != sentinel[ch];
                if (a[offset] != b[offset]) {
                    changed = 1;
                    ++stats->differing_color_words;
                    uint32_t ulp = ulp_distance(a[offset], b[offset], stats);
                    if (ulp > stats->max_color_ulp) stats->max_color_ulp = ulp;
                }
            }
        }
        stats->differing_pixels += changed;
        stats->written_pixels += wrote;
    }
}

static void compare_vertices(int count, int words, const unsigned char *integer,
                             const uint32_t *a, const uint32_t *b, Comparison *stats) {
    for (int v = 0; v < count; ++v) {
        int changed = 0;
        for (int c = 0; c < words; ++c) {
            int at = v * words + c;
            if (a[at] != b[at]) {
                changed = 1;
                ++stats->differing_vertex_words;
                if (!integer[c]) {
                    uint32_t ulp = ulp_distance(a[at], b[at], stats);
                    if (ulp > stats->max_vertex_ulp) stats->max_vertex_ulp = ulp;
                }
            }
        }
        stats->differing_vertices += changed;
    }
}

const char *gpu_compare(const Programs *a, const Programs *b, int kind, unsigned seed,
                        int width, const char *mapping, Comparison *result) {
    memset(result, 0, sizeof *result);
    Fixture fixture_a = {0}, fixture_b = {0};
    uint32_t *data_a = NULL, *data_b = NULL;
    const char *status = error_text;
    int outputs = color_outputs(a->render), outputs_b = color_outputs(b->render);
    if (outputs < 0 || outputs_b < 0) goto done;
    if (outputs != outputs_b) {
        status = "fragment output locations changed";
        goto done;
    }
    int words = target_words(outputs);
    size_t pixels = (size_t)width * width, size = pixels * words * sizeof(uint32_t);
    data_a = malloc(size);
    data_b = malloc(size);
    if (!data_a || !data_b) {
        gpu_fail("allocating framebuffer readback");
        goto done;
    }
    if (!prepare_target(width, outputs) ||
        !setup_fixture(&fixture_a, a->render, kind, seed, width) ||
        !setup_fixture(&fixture_b, b->render, kind, seed, width) ||
        !render(a->render, &fixture_a, width, outputs, data_a) ||
        !render(b->render, &fixture_b, width, outputs, data_b)) goto done;
    compare_pixels(pixels, words, data_a, data_b, result);
    delete_fixture(&fixture_a);
    delete_fixture(&fixture_b);
    free(data_a); data_a = NULL;
    free(data_b); data_b = NULL;

    unsigned char integer[128];
    words = feedback_layout(a->feedback, b->feedback, mapping, integer, sizeof integer);
    if (words < 0) {
        status = "vertex output names or types changed";
        goto done;
    }
    if (!words ||
        !setup_fixture(&fixture_a, a->feedback, kind, seed, width) ||
        !setup_fixture(&fixture_b, b->feedback, kind, seed, width)) goto done;
    if (fixture_a.vertex_count != fixture_b.vertex_count) {
        status = "vertex fixture draw counts changed";
        goto done;
    }
    size = (size_t)fixture_a.vertex_count * words * sizeof(uint32_t);
    data_a = malloc(size);
    data_b = malloc(size);
    if (!data_a || !data_b) {
        gpu_fail("allocating transform-feedback readback");
        goto done;
    }
    if (!feedback(a->feedback, &fixture_a, size, data_a) ||
        !feedback(b->feedback, &fixture_b, size, data_b)) goto done;
    result->captured_vertices = fixture_a.vertex_count;
    result->captured_vertex_words = fixture_a.vertex_count * words;
    compare_vertices(fixture_a.vertex_count, words, integer, data_a, data_b, result);
    status = NULL;
done:
    delete_fixture(&fixture_a);
    delete_fixture(&fixture_b);
    free(data_a);
    free(data_b);
    return status;
}

int gpu_fragments(const Programs *program, int kind, unsigned seed, int width) {
    Fixture fixture = {0};
    GLuint query = 0, result = 0;
    int outputs = color_outputs(program->render);
    if (outputs < 0 || !prepare_target(width, outputs) ||
        !setup_fixture(&fixture, program->render, kind, seed, width)) {
        delete_fixture(&fixture);
        return -1;
    }
    glUseProgram(program->render);
    bind_fixture(&fixture);
    clear_target(outputs);
    glGenQueries(1, &query);
    glBeginQuery(GL_SAMPLES_PASSED, query);
    draw(&fixture);
    glEndQuery(GL_SAMPLES_PASSED);
    glGetQueryObjectuiv(query, GL_QUERY_RESULT, &result);
    glDeleteQueries(1, &query);
    delete_fixture(&fixture);
    return gl_ok("measuring surviving fragments") ? (int)result : -1;
}

static void timed(GLuint query, GLuint program, const Fixture *fixture, int batch) {
    glUseProgram(program);
    bind_fixture(fixture);
    glBeginQuery(GL_TIME_ELAPSED, query);
    for (int j = 0; j < batch; ++j) draw(fixture);
    glEndQuery(GL_TIME_ELAPSED);
}

const char *gpu_time(const Programs *a, const Programs *b, int kind, unsigned seed,
                     int width, int samples, int batch, int order, uint64_t *a_ns, uint64_t *b_ns) {
    Fixture fixtures[2] = {0};
    const char *status = error_text;
    GLuint programs[] = {a->render, b->render};
    GLuint queries[128];
    int outputs = color_outputs(a->render);
    if (samples <= 0 || samples > 64 || batch <= 0) {
        gpu_fail("invalid timing sample or draw batch count");
        return status;
    }
    if (outputs < 0 || outputs != color_outputs(b->render)) return "incompatible fragment timing outputs";
    if (!prepare_target(width, outputs) ||
        !setup_fixture(&fixtures[0], programs[0], kind, seed, width) ||
        !setup_fixture(&fixtures[1], programs[1], kind, seed, width)) goto done;
    clear_target(outputs);
    for (int i = 0; i < 2; ++i) {
        glUseProgram(programs[i]);
        bind_fixture(&fixtures[i]);
        for (int j = 0; j < 10; ++j) draw(&fixtures[i]);
    }
    glGenQueries(samples * 2, queries);
    for (int i = 0; i < samples; ++i) {
        int first = (i + order) & 1;
        timed(queries[2 * i + first], programs[first], &fixtures[first], batch);
        timed(queries[2 * i + 1 - first], programs[1 - first], &fixtures[1 - first], batch);
    }
    for (int i = 0; i < samples; ++i) {
        GLuint64 first, second;
        glGetQueryObjectui64v(queries[2 * i], GL_QUERY_RESULT, &first);
        glGetQueryObjectui64v(queries[2 * i + 1], GL_QUERY_RESULT, &second);
        a_ns[i] = first;
        b_ns[i] = second;
    }
    glDeleteQueries(samples * 2, queries);
    if (gl_ok("running elapsed timer queries")) status = NULL;
done:
    delete_fixture(&fixtures[0]);
    delete_fixture(&fixtures[1]);
    return status;
}

/* result: baseline bytes, variant bytes, byte identity, baseline format, variant format */
const char *gpu_binary(const Programs *a, const Programs *b, int *result) {
    GLuint programs[] = {a->render, b->render};
    unsigned char *binary[2] = {0};
    GLenum formats[2];
    const char *status = error_text;
    for (int i = 0; i < 2; ++i) {
        GLint capacity;
        glGetProgramiv(programs[i], GL_PROGRAM_BINARY_LENGTH, &capacity);
        if (capacity <= 0) {
            status = "driver did not expose a linked program binary";
            goto done;
        }
        binary[i] = malloc((size_t)capacity);
        if (!binary[i]) {
            gpu_fail("allocating driver binary");
            goto done;
        }
        glGetProgramBinary(programs[i], capacity, &result[i], &formats[i], binary[i]);
        result[3 + i] = (int)formats[i];
        if (result[i] <= 0 || !gl_ok("reading driver program binary")) goto done;
    }
    result[2] = formats[0] == formats[1] && result[0] == result[1] &&
                memcmp(binary[0], binary[1], (size_t)result[0]) == 0;
    status = NULL;
done:
    free(binary[0]);
    free(binary[1]);
    return status;
}
