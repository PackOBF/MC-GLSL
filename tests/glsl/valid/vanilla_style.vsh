#version 150

#moj_import <minecraft:fog.glsl>
#moj_import "relative/thing.glsl"

in vec3 Position;
uniform mat4 ModelViewMat;

void main() {
#ifdef ALPHA_CUTOUT
    vec4 p = ModelViewMat * vec4(Position, 1.0);
    #ifndef NO_OVERLAY
    p.x += 0.0;
    #endif
#elif defined(OTHER)
    vec4 p = vec4(0.0);
#else
    vec4 p = vec4(1.0);
#endif
    gl_Position = p;
}
