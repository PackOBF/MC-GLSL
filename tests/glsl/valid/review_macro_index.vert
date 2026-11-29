#version 450
int accessCount = 0;
int nextIndex() { accessCount++; return 0; }
#define SLOT values[nextIndex()]
void main() {
    int values[1] = int[1](1);
    SLOT = SLOT + 3;
    gl_Position = vec4(accessCount);
}
