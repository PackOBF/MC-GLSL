#define GL_GLEXT_PROTOTYPES
#include <GL/gl.h>
#include <GL/glext.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "runner.h"

enum { TEX_SIZE = 32, CLOUD_QUADS = 12 };

static uint32_t step(uint32_t *state) {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    return *state;
}

static uint32_t named_seed(const char *name, unsigned seed) {
    uint32_t hash = 2166136261u ^ seed;
    for (; *name; ++name) hash = (hash ^ (unsigned char)*name) * 16777619u;
    return hash ? hash : 1;
}

static float unit(uint32_t *state) {
    return (float)(step(state) >> 8) * 0x1p-24f;
}

static int equals(const char *a, const char *b) {
    return strcmp(a, b) == 0;
}

static GLuint buffer(Fixture *fixture) {
    GLuint value = 0;
    if (fixture->buffer_count == MAX_OBJECTS) {
        gpu_fail("fixture buffer capacity exhausted");
        return 0;
    }
    glGenBuffers(1, &value);
    fixture->buffers[fixture->buffer_count++] = value;
    return value;
}

void delete_fixture(Fixture *fixture) {
    glDeleteTextures(fixture->texture_count, fixture->textures);
    glDeleteBuffers(fixture->buffer_count, fixture->buffers);
    glDeleteVertexArrays(1, &fixture->vao);
    memset(fixture, 0, sizeof *fixture);
}

void bind_fixture(const Fixture *fixture) {
    glBindVertexArray(fixture->vao);
    for (unsigned block = 0; block < fixture->ubo_count; ++block)
        glBindBufferBase(GL_UNIFORM_BUFFER, block, fixture->ubos[block]);
    for (unsigned i = 0; i < fixture->texture_count; ++i) {
        glActiveTexture(GL_TEXTURE0 + i);
        glBindTexture(fixture->targets[i], fixture->textures[i]);
    }
    glActiveTexture(GL_TEXTURE0);
}

static int type_info(GLenum type, int *cols, int *rows, GLenum *base) {
    *cols = 1;
    *rows = 1;
    *base = GL_FLOAT;
    switch (type) {
        case GL_FLOAT: return 1;
        case GL_FLOAT_VEC2: *rows = 2; return 1;
        case GL_FLOAT_VEC3: *rows = 3; return 1;
        case GL_FLOAT_VEC4: *rows = 4; return 1;
        case GL_INT: case GL_BOOL: *base = GL_INT; return 1;
        case GL_INT_VEC2: case GL_BOOL_VEC2: *base = GL_INT; *rows = 2; return 1;
        case GL_INT_VEC3: case GL_BOOL_VEC3: *base = GL_INT; *rows = 3; return 1;
        case GL_INT_VEC4: case GL_BOOL_VEC4: *base = GL_INT; *rows = 4; return 1;
        case GL_UNSIGNED_INT: *base = GL_UNSIGNED_INT; return 1;
        case GL_UNSIGNED_INT_VEC2: *base = GL_UNSIGNED_INT; *rows = 2; return 1;
        case GL_UNSIGNED_INT_VEC3: *base = GL_UNSIGNED_INT; *rows = 3; return 1;
        case GL_UNSIGNED_INT_VEC4: *base = GL_UNSIGNED_INT; *rows = 4; return 1;
        case GL_FLOAT_MAT2: *cols = 2; *rows = 2; return 1;
        case GL_FLOAT_MAT3: *cols = 3; *rows = 3; return 1;
        case GL_FLOAT_MAT4: *cols = 4; *rows = 4; return 1;
        case GL_FLOAT_MAT2x3: *cols = 2; *rows = 3; return 1;
        case GL_FLOAT_MAT2x4: *cols = 2; *rows = 4; return 1;
        case GL_FLOAT_MAT3x2: *cols = 3; *rows = 2; return 1;
        case GL_FLOAT_MAT3x4: *cols = 3; *rows = 4; return 1;
        case GL_FLOAT_MAT4x2: *cols = 4; *rows = 2; return 1;
        case GL_FLOAT_MAT4x3: *cols = 4; *rows = 3; return 1;
        default: return 0;
    }
}

static float uniform_float(const char *name, int kind, unsigned seed, int width,
                           int cols, int rows, int col, int row, uint32_t *state) {
    float random = unit(state);
    if (cols > 1) {
        if (equals(name, "ProjMat") && kind == LEGACY_POST) {
            if (col == 3 && row < 2) return -1.f;
            return col == row ? (col < 2 ? 2.f / TEX_SIZE : 1.f) : 0.f;
        }
        if (equals(name, "ProjectionMatrix") && kind == SPRITE) {
            if (col == 3 && row < 2) return -1.f;
            return col == row ? (col < 2 ? 2.f : 1.f) : 0.f;
        }
        if (col == 3 && row < 3 && kind != LEGACY_POST) return (random - .5f) * .02f;
        if (col == row) return 1.f + (random - .5f) * .025f;
        return 0.f;
    }
    if (equals(name, "ScreenSize")) return (float)width;
    if (equals(name, "InSize") || equals(name, "OutSize") || equals(name, "TextureSize"))
        return TEX_SIZE;
    if (equals(name, "Radius") || equals(name, "LineWidth")) return 1.f + 3.f * random;
    if (equals(name, "Resolution")) return 4.f + 12.f * random;
    if (equals(name, "ColorModulator") || equals(name, "ColorModulate"))
        return .75f + random * .25f;
    if (equals(name, "FogStart") || strstr(name, "Start")) return .08f + random * .12f;
    if (equals(name, "FogEnd") || strstr(name, "End")) return 1.1f + random * 1.6f;
    if (equals(name, "CloudOffset")) return row == 2 ? -.4f : -.8f;
    if (equals(name, "CellSize")) return row == 1 ? .7f : .4f;
    if (equals(name, "CameraOffset") || equals(name, "ModelOffset") || equals(name, "ChunkOffset"))
        return (random - .5f) * .08f;
    if (equals(name, "UPadding") || equals(name, "VPadding")) return .02f * random;
    if (equals(name, "InScale")) return .8f + .4f * random;
    if (equals(name, "InOffset")) return (random - .5f) * .35f;
    if (equals(name, "InRotation")) return (random - .5f) * 60.f;
    if (equals(name, "BlurDir")) return row == (int)(seed & 1u) ? 1.f : 0.f;
    if (equals(name, "Scissor")) return row < 2 ? .15f : .85f;
    if (equals(name, "Vignette")) return row < 2 ? .25f : .75f;
    if (equals(name, "GlintAlpha") || equals(name, "ChunkVisibility")) return .65f + .35f * random;
    if (rows == 3 && strstr(name, "Direction")) return row == 2 ? 1.f : random * .4f - .2f;
    return .13f + .75f * random;
}

static int uniform_int(const char *name, unsigned seed, uint32_t *state) {
    if (equals(name, "CameraBlockPos") || equals(name, "ChunkPosition") || equals(name, "MipMapLevel"))
        return 0;
    if (equals(name, "TextureSize")) return TEX_SIZE;
    if (equals(name, "EndPortalLayers") || equals(name, "MenuBlurRadius")) return 2 + (int)(step(state) % 4);
    return (int)(seed & 1u);
}

static int bind_sampler(Fixture *fixture, GLuint program, GLint location,
                        const char *name, GLenum type, unsigned seed) {
    uint32_t state = named_seed(name, seed);
    unsigned index = fixture->texture_count;
    GLint max_units = 0;
    glGetIntegerv(GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS, &max_units);
    if (index >= MAX_OBJECTS || index >= (unsigned)max_units)
        return gpu_fail("texture capacity exhausted for %s", name);
    GLenum target;
    switch (type) {
        case GL_SAMPLER_2D: target = GL_TEXTURE_2D; break;
        case GL_SAMPLER_CUBE: target = GL_TEXTURE_CUBE_MAP; break;
        case GL_INT_SAMPLER_BUFFER: target = GL_TEXTURE_BUFFER; break;
        default: return gpu_fail("unsupported uniform type 0x%x for %s", type, name);
    }
    GLuint tex;
    glGenTextures(1, &tex);
    fixture->textures[index] = tex;
    fixture->targets[index] = target;
    ++fixture->texture_count;
    glActiveTexture(GL_TEXTURE0 + index);
    glBindTexture(target, tex);
    if (target == GL_TEXTURE_BUFFER) {
        /* CloudFaces stores three signed byte-sized values per quad. Keep the
           direction within [0, 5], since it indexes a GLSL constant array. */
        GLint faces[3 * CLOUD_QUADS];
        for (int k = 0; k < CLOUD_QUADS; ++k) {
            faces[3 * k] = (k / 2) % 2;
            faces[3 * k + 1] = (k / 4) % 2;
            faces[3 * k + 2] = (k % 6) | (int)(step(&state) & 0x30u);
        }
        GLuint data = buffer(fixture);
        if (!data) return 0;
        glBindBuffer(GL_TEXTURE_BUFFER, data);
        glBufferData(GL_TEXTURE_BUFFER, sizeof faces, faces, GL_STATIC_DRAW);
        glTexBuffer(GL_TEXTURE_BUFFER, GL_R32I, data);
    } else {
        int cube = target == GL_TEXTURE_CUBE_MAP;
        int depth = strstr(name, "Depth") != NULL;
        float image[TEX_SIZE * TEX_SIZE * 4];
        for (int face = 0; face < (cube ? 6 : 1); ++face) {
            for (int level = 0, size = TEX_SIZE; size; ++level, size /= 2) {
                for (int p = 0; p < size * size; ++p) {
                    for (int c = 0; c < 4; ++c) {
                        float value = unit(&state);
                        image[4 * p + c] = c < 3 || depth ? value :
                            (p % 11 == 0 ? 0.f : .52f + .48f * value);
                    }
                }
                GLenum face_target = cube ? GL_TEXTURE_CUBE_MAP_POSITIVE_X + face : target;
                glTexImage2D(face_target, level, depth ? GL_R32F : GL_RGBA32F,
                             size, size, 0, GL_RGBA, GL_FLOAT, image);
            }
        }
        int linear = (seed & 1u) != 0;
        glTexParameteri(target, GL_TEXTURE_MIN_FILTER, linear ? GL_LINEAR_MIPMAP_LINEAR : GL_NEAREST_MIPMAP_NEAREST);
        glTexParameteri(target, GL_TEXTURE_MAG_FILTER, linear ? GL_LINEAR : GL_NEAREST);
        glTexParameteri(target, GL_TEXTURE_WRAP_S, cube ? GL_CLAMP_TO_EDGE : GL_REPEAT);
        glTexParameteri(target, GL_TEXTURE_WRAP_T, cube ? GL_CLAMP_TO_EDGE : GL_REPEAT);
    }
    glProgramUniform1i(program, location, (GLint)index);
    return 1;
}

static int uniforms(Fixture *fixture, GLuint program, int kind, unsigned seed, int width) {
    GLint blocks, count;
    glGetProgramiv(program, GL_ACTIVE_UNIFORM_BLOCKS, &blocks);
    glGetProgramiv(program, GL_ACTIVE_UNIFORMS, &count);
    if (blocks > MAX_OBJECTS) return gpu_fail("too many uniform blocks: %d", blocks);
    unsigned char *bytes[MAX_OBJECTS] = {0};
    GLint sizes[MAX_OBJECTS];
    int ok = 0;
    for (int b = 0; b < blocks; ++b) {
        glGetActiveUniformBlockiv(program, b, GL_UNIFORM_BLOCK_DATA_SIZE, &sizes[b]);
        bytes[b] = calloc((size_t)sizes[b], 1);
        if (!bytes[b]) {
            gpu_fail("allocating uniform block %d", b);
            goto done;
        }
    }
    for (GLint i = 0; i < count; ++i) {
        GLenum properties[] = {GL_TYPE, GL_ARRAY_SIZE, GL_BLOCK_INDEX, GL_OFFSET,
                               GL_ARRAY_STRIDE, GL_MATRIX_STRIDE, GL_IS_ROW_MAJOR, GL_LOCATION};
        GLint fields[8];
        char name[256];
        glGetProgramResourceiv(program, GL_UNIFORM, i, 8, properties, 8, NULL, fields);
        glGetProgramResourceName(program, GL_UNIFORM, i, sizeof name, NULL, name);
        GLenum type = (GLenum)fields[0], base;
        int cols, rows, length = fields[1], block = fields[2], loc = fields[7];
        if (block < 0 && loc < 0) continue;
        char *member = strrchr(name, '.');
        member = member ? member + 1 : name;
        char *subscript = strchr(member, '[');
        if (subscript) *subscript = 0;
        if (!type_info(type, &cols, &rows, &base)) {
            if (block >= 0 || length != 1) {
                gpu_fail("unsupported resource %s (type 0x%x, array size %d)", name, type, length);
                goto done;
            }
            if (!bind_sampler(fixture, program, loc, name, type, seed)) goto done;
            continue;
        }
        uint32_t state = named_seed(name, seed);
        for (int element = 0; element < length; ++element) {
            float f[16] = {0};
            GLint iv[4] = {0};
            GLuint uv[4] = {0};
            for (int col = 0; col < cols; ++col) {
                for (int row = 0; row < rows; ++row) {
                    const void *word;
                    if (base == GL_FLOAT) {
                        const int offset = col * rows + row;
                        f[offset] = uniform_float(member, kind, seed, width, cols, rows, col, row, &state);
                        word = &f[offset];
                    } else {
                        iv[row] = uniform_int(member, seed, &state);
                        uv[row] = (GLuint)iv[row];
                        word = base == GL_INT ? (void *)&iv[row] : (void *)&uv[row];
                    }
                    if (block < 0) continue;
                    int offset = fields[3] + element * fields[4];
                    if (cols > 1 && fields[6]) offset += row * fields[5] + col * 4;
                    else offset += col * fields[5] + row * 4;
                    if (offset < 0 || offset > sizes[block] - 4) {
                        gpu_fail("invalid reflected block offset for %s: %d", name, offset);
                        goto done;
                    }
                    memcpy(bytes[block] + offset, word, 4);
                }
            }
            if (block >= 0) continue;
            if (cols > 1) {
                if (cols == 4 && rows == 4) glProgramUniformMatrix4fv(program, loc + element, 1, GL_FALSE, f);
                else if (cols == 3 && rows == 3) glProgramUniformMatrix3fv(program, loc + element, 1, GL_FALSE, f);
                else if (cols == 2 && rows == 2) glProgramUniformMatrix2fv(program, loc + element, 1, GL_FALSE, f);
                else {
                    gpu_fail("unsupported standalone matrix shape: %s", name);
                    goto done;
                }
            } else if (base == GL_FLOAT) {
                switch (rows) {
                    case 1: glProgramUniform1fv(program, loc + element, 1, f); break;
                    case 2: glProgramUniform2fv(program, loc + element, 1, f); break;
                    case 3: glProgramUniform3fv(program, loc + element, 1, f); break;
                    case 4: glProgramUniform4fv(program, loc + element, 1, f); break;
                }
            } else if (base == GL_UNSIGNED_INT) {
                switch (rows) {
                    case 1: glProgramUniform1uiv(program, loc + element, 1, uv); break;
                    case 2: glProgramUniform2uiv(program, loc + element, 1, uv); break;
                    case 3: glProgramUniform3uiv(program, loc + element, 1, uv); break;
                    case 4: glProgramUniform4uiv(program, loc + element, 1, uv); break;
                }
            } else {
                switch (rows) {
                    case 1: glProgramUniform1iv(program, loc + element, 1, iv); break;
                    case 2: glProgramUniform2iv(program, loc + element, 1, iv); break;
                    case 3: glProgramUniform3iv(program, loc + element, 1, iv); break;
                    case 4: glProgramUniform4iv(program, loc + element, 1, iv); break;
                }
            }
        }
    }
    for (int b = 0; b < blocks; ++b) {
        GLuint name = buffer(fixture);
        if (!name) goto done;
        glBindBuffer(GL_UNIFORM_BUFFER, name);
        glBufferData(GL_UNIFORM_BUFFER, sizes[b], bytes[b], GL_STATIC_DRAW);
        glUniformBlockBinding(program, b, (GLuint)b);
        glBindBufferBase(GL_UNIFORM_BUFFER, (GLuint)b, name);
        fixture->ubos[fixture->ubo_count++] = name;
    }
    ok = 1;
done:
    for (int b = 0; b < blocks; ++b) free(bytes[b]);
    return ok;
}

static int geometry(Fixture *fixture, GLuint program, int kind, unsigned seed) {
    GLint count;
    glGetProgramiv(program, GL_ACTIVE_ATTRIBUTES, &count);
    int active = 0;
    glGenVertexArrays(1, &fixture->vao);
    glBindVertexArray(fixture->vao);
    for (int i = 0; i < count; ++i) {
        GLint length;
        GLenum type, base;
        char name[256];
        glGetActiveAttrib(program, (GLuint)i, sizeof name, NULL, &length, &type, name);
        GLint location = glGetAttribLocation(program, name);
        if (location < 0) continue;
        ++active;
        int cols, rows;
        if (length != 1 || !type_info(type, &cols, &rows, &base) || cols != 1)
            return gpu_fail("unsupported attribute %s (type 0x%x)", name, type);
        float f[GRID * GRID][4];
        GLint iv[GRID * GRID][4];
        GLuint uv[GRID * GRID][4];
        uint32_t state = named_seed(name, seed);
        for (int p = 0; p < GRID * GRID; ++p) {
            float x = (float)(p % GRID) / (GRID - 1);
            float y = (float)(p / GRID) / (GRID - 1);
            for (int c = 0; c < 4; ++c) {
                float r = unit(&state);
                f[p][c] = r;
                iv[p][c] = (int)(r * TEX_SIZE);
                if (equals(name, "UV2")) iv[p][c] = (int)(r * 16.f) * 16;
                uv[p][c] = (GLuint)iv[p][c];
                if (equals(name, "Color")) {
                    if (p % 17 == 0) f[p][c] = c == 0 ? -0.f : 0.f;
                    else if (p % 11 == 0) f[p][c] = c == 0 ? 0x1p-126f : 1.f;
                    else if (c == 3) f[p][c] = .55f + .45f * r;
                }
                if (equals(name, "LineWidth")) f[p][c] = 3.f + 5.f * r;
                if (equals(name, "Normal")) f[p][c] = c == 0 ? .85f + .15f * r : r * .6f - .3f;
                if (equals(name, "UV0")) f[p][c] = c == 0 ? x : y;
            }
            if (equals(name, "Position")) {
                f[p][0] = kind == LEGACY_POST ? x * TEX_SIZE : x * 2.04f - 1.02f;
                f[p][1] = kind == LEGACY_POST ? y * TEX_SIZE : y * 2.04f - 1.02f;
                f[p][2] = .2f + .02f * (f[p][2] - .5f);
                f[p][3] = 1.f;
                if (p % GRID && p % GRID != GRID - 1) f[p][0] += (f[p][2] - .2f) * .4f;
                if (p / GRID && p / GRID != GRID - 1) f[p][1] -= (f[p][2] - .2f) * .4f;
            }
        }
        GLuint vbo = buffer(fixture);
        if (!vbo) return 0;
        glBindBuffer(GL_ARRAY_BUFFER, vbo);
        if (base == GL_FLOAT) {
            glBufferData(GL_ARRAY_BUFFER, sizeof f, f, GL_STATIC_DRAW);
            glVertexAttribPointer(location, rows, base, GL_FALSE, sizeof f[0], NULL);
        } else {
            glBufferData(GL_ARRAY_BUFFER, sizeof iv, base == GL_INT ? (void *)iv : (void *)uv, GL_STATIC_DRAW);
            glVertexAttribIPointer(location, rows, base, sizeof iv[0], NULL);
        }
        glEnableVertexAttribArray(location);
    }
    GLuint indices[(GRID - 1) * (GRID - 1) * 6];
    int n = 0;
    if (kind == SPRITE) {
        int patterns[] = {0, 8, 16};
        for (int group = 0; group < 3; ++group)
            for (int offset = 0; offset < 6; ++offset)
                indices[n++] = (GLuint)(patterns[group] + offset);
    } else if (kind == CLOUD) {
        for (int quad = 0; quad < CLOUD_QUADS; ++quad) {
            GLuint start = (GLuint)quad * 4u;
            indices[n++] = start;
            indices[n++] = start + 1;
            indices[n++] = start + 2;
            indices[n++] = start + 2;
            indices[n++] = start + 3;
            indices[n++] = start;
        }
    } else if (active && kind != POINTS) {
        for (int y = 0; y < GRID - 1; ++y) {
            for (int x = 0; x < GRID - 1; ++x) {
                GLuint start = (GLuint)(y * GRID + x);
                indices[n++] = start;
                indices[n++] = start + 1;
                indices[n++] = start + GRID;
                indices[n++] = start + GRID;
                indices[n++] = start + 1;
                indices[n++] = start + GRID + 1;
            }
        }
    }
    fixture->vertex_count = kind == SPRITE ? 22 : kind == CLOUD ? CLOUD_QUADS * 4 : active ? GRID * GRID : 3;
    fixture->draw_count = n ? n : fixture->vertex_count;
    fixture->indexed = n != 0;
    fixture->mode = kind == POINTS ? GL_POINTS : GL_TRIANGLES;
    if (n) {
        GLuint ebo = buffer(fixture);
        if (!ebo) return 0;
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ebo);
        glBufferData(GL_ELEMENT_ARRAY_BUFFER, (GLsizeiptr)(sizeof indices[0] * n), indices, GL_STATIC_DRAW);
    }
    return 1;
}

int setup_fixture(Fixture *fixture, GLuint program, int kind, unsigned seed, int width) {
    if (!geometry(fixture, program, kind, seed) || !uniforms(fixture, program, kind, seed, width)) return 0;
    glActiveTexture(GL_TEXTURE0);
    GLenum error = glGetError();
    return error == GL_NO_ERROR || gpu_fail("setting up fixture: GL error 0x%x", error);
}
