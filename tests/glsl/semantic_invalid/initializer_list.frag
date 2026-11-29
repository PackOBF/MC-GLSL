#version 430
// expect-validation: type-mismatch
void main() { vec3 value = { 1.0, true, 3.0 }; }
