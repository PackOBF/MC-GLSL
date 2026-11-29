#version 450
#define SCALE(value) value * 2
#define SUM 2 + 3
void main() {
    gl_Position = vec4(SCALE((2 + 3)), (SUM) * 2, 0, 1);
}
