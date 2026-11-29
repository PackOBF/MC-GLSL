#version 330
in vec3 Position;
out float line;

void main() {
    gl_Position = vec4(Position, 1.0);
    line = float(__LINE__);
}
