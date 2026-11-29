#version 450
#define INCREMENT_BOTH x++; y++
void main() {
    int x=0, y=0;
    if (gl_VertexID > 1) { INCREMENT_BOTH; }
    gl_Position = vec4(x, y, 0, 1);
}
