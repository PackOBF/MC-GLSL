#ifndef GPU_EQUIV_RUNNER_H
#define GPU_EQUIV_RUNNER_H

#include <stdint.h>

enum { GRID = 13, MAX_OBJECTS = 256, MAX_OUTPUTS = 8 };

typedef struct {
    unsigned render;
    unsigned feedback;
} Programs;

typedef struct {
    unsigned vao, buffers[MAX_OBJECTS], textures[MAX_OBJECTS];
    unsigned buffer_count, texture_count;
    int vertex_count, draw_count, indexed;
    unsigned mode, ubos[MAX_OBJECTS], ubo_count;
    unsigned targets[MAX_OBJECTS];
} Fixture;

typedef struct {
    int written_pixels, differing_pixels, differing_color_words, differing_depth_words;
    int captured_vertices, captured_vertex_words, differing_vertices, differing_vertex_words;
    int nonfinite_word_differences;
    uint32_t max_ulp, max_color_ulp, max_depth_ulp, max_vertex_ulp;
} Comparison;

const char *gpu_error(void);
const char *gpu_init(int allow_software);
int gpu_link(const char *vertex, const char *fragment, const char *attributes, const char *mapping, Programs *program);
void gpu_delete(Programs *program);
const char *gpu_compare(const Programs *a, const Programs *b, int kind, unsigned seed,
                        int width, const char *mapping, Comparison *result);
const char *gpu_time(const Programs *a, const Programs *b, int kind, unsigned seed,
                     int width, int samples, int batch, int order, uint64_t *a_ns, uint64_t *b_ns);
const char *gpu_binary(const Programs *a, const Programs *b, int *result);
int gpu_fragments(const Programs *program, int kind, unsigned seed, int width);

/* Fixture geometry modes */
enum { MESH, LEGACY_POST, SPRITE, CLOUD, POINTS };

int setup_fixture(Fixture *fixture, unsigned program, int kind, unsigned seed, int width);
void bind_fixture(const Fixture *fixture);
void delete_fixture(Fixture *fixture);
int gpu_fail(const char *fmt, ...);

#endif
