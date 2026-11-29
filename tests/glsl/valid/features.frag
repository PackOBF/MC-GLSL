#version 450 core
// Constructs that the vanilla corpus does not exercise.
#extension GL_ARB_separate_shader_objects : enable
#define SQR(x) ((x) * (x))
#define CAT(a, b) a##b
#define PI 3.14159265358979
#define EMPTY
#define LONG_MACRO 1 + \
    2 + \
    3

struct Material {
    vec3 albedo;
    float roughness[2];
};

struct Light { vec3 dir; float power; } sun = Light(vec3(0.0, 1.0, 0.0), 2.0);

layout(std140, binding = 1) uniform Scene {
    mat4 viewProj;
    Material materials[4];
} scene;

layout(binding = 0) uniform sampler2D albedoTex;
layout(location = 0) flat in int materialId;
layout(location = 1) smooth in vec2 uv;
layout(location = 2) noperspective in vec3 normalVS;
layout(location = 0) out vec4 outColor;

const float weights[3][2] = float[3][2](float[2](0.25, 0.5), float[2](0.125, 0.0625), float[2](1e-3, 1.5e3));
const int bits = 0x0F | 017 | 3;
const uint mask = 0xFFFFFFFFu;

float shade(in vec3 n, const in Light l, out float aux, inout int counter) {
    aux = max(dot(n, l.dir), 0.0);
    counter++;
    return aux * l.power;
}

float sum(float a[3]) { return a[0] + a[1] + a[2]; }


void main() {
    int counter = 0;
    float aux;
    float s = shade(normalize(normalVS), sun, aux, counter);
    vec3 c = texture(albedoTex, uv).rgb * scene.materials[materialId].albedo;
    switch (materialId) {
    case 0:
        c *= 2.0;
        break;
    case 1:
    case 2: {
        c = c.bgr;
        break;
    }
    default:
        c = vec3(SQR(s));
    }
    int i = 0;
    do {
        i += 1;
        if (i == 2) continue;
    } while (i < 4);
    for (int j = 0, k = 3; j < k; ++j, --k) {
        c += vec3(weights[j][0]);
    }
    while (bool more = counter < 3) {
        counter++;
    }
    float arr[3] = {1.0, 2.0, 3.0,};
    c *= sum(arr) * float(LONG_MACRO) / PI;
    c = c.length() > 2 ? c.zyx : -c;
    c.x = (c.y, c.z);
    outColor = vec4(c, 1.0 - float(bits & int(mask >> 28u)));
#if 0
    This branch is prose, isn't valid GLSL { and stays preserved.
#elif defined(EMPTY) && (SQR(2) > 3)
    outColor.a = 1.0;
#else
    outColor.a = 0.0;
#endif
}
